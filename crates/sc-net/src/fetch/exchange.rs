use std::future::Future;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use wreq::Method;

use super::headers::{incoming, outgoing};
use super::types::{FetchRequest, Head, NetKind, net_kind};
use crate::attempt::Role;
use crate::dns::Fallback;
use crate::edge::{Hop, Tier};
use crate::fail::{self, FailKind};
use crate::pace::PaceTracker;
use crate::pro::ProClient;
use crate::trace;
use crate::traced::Tracer;

const BODY_STALL: Duration = Duration::from_secs(10);
const PINGS_GAVE_UP: &str = "keep-alive timed out";
const FOLLOW: bool = true;

pub(crate) async fn perform(
    pooled: &wreq::Client,
    fresh: &wreq::Client,
    pro: &ProClient,
    tracer: &Tracer,
    dns: &Fallback,
    pace: &PaceTracker,
    request: FetchRequest,
) -> (Head, Vec<u8>) {
    let id = request
        .trace
        .clone()
        .filter(|id| trace::valid_trace(id))
        .unwrap_or_else(trace::new_trace);
    let (head, body, answered_in) =
        trace::within(id, exchange(pooled, fresh, pro, tracer, dns, &request)).await;
    if let Some(took) = answered_in {
        pace.note(took);
    }
    (head, body)
}

pub(super) async fn exchange(
    pooled: &wreq::Client,
    fresh: &wreq::Client,
    pro: &ProClient,
    tracer: &Tracer,
    dns: &Fallback,
    request: &FetchRequest,
) -> (Head, Vec<u8>, Option<Duration>) {
    exchange_with_stall(pooled, fresh, pro, tracer, dns, request, BODY_STALL).await
}

pub(super) async fn exchange_with_stall(
    pooled: &wreq::Client,
    fresh: &wreq::Client,
    pro: &ProClient,
    tracer: &Tracer,
    dns: &Fallback,
    request: &FetchRequest,
    body_stall: Duration,
) -> (Head, Vec<u8>, Option<Duration>) {
    let deadline = request
        .timeout_ms
        .map(|ms| tokio::time::Instant::now() + Duration::from_millis(ms));
    let Ok(method) = Method::from_bytes(request.method.to_ascii_uppercase().as_bytes()) else {
        return (Head::failed(NetKind::Other, "bad method"), Vec::new(), None);
    };
    let headers = outgoing(&method, &request.headers, request.body.is_some());
    let replayable = matches!(method, Method::GET | Method::HEAD)
        && request.route.as_ref().is_none_or(|route| route.last);
    let hop = Hop {
        url: request.url.clone(),
        tier: request
            .route
            .as_ref()
            .map_or(Tier::Direct, |route| route.tier),
        origin: request
            .route
            .as_ref()
            .map_or_else(String::new, |route| route.origin.clone()),
    };
    let role = Role::of_index(
        request
            .route
            .as_ref()
            .map_or(0, |route| usize::from(route.attempt)),
    );
    let mut stalled = false;
    let (response, flight, answered_in) = loop {
        let client = if stalled { fresh } else { pooled };
        let asked = Instant::now();
        let (builder, flight) = tracer.begin(client, method.clone(), &hop, role, "api");
        let flight = if request.long_poll {
            flight.unrecorded()
        } else {
            flight
        };
        let mut builder = builder.headers(headers.clone());
        if let Some(body) = request.body.clone() {
            builder = builder.body(body);
        }
        let tier = request.route.as_ref().map(|_| hop.tier);
        match within(deadline, pro.send_routed(builder, FOLLOW, tier)).await {
            None => {
                suspect(dns, request);
                flight.failed(FailKind::Timeout, "no answer in time");
                return (
                    Head::failed(NetKind::Timeout, "no answer in time"),
                    Vec::new(),
                    None,
                );
            }
            Some(Err(error)) if replayable && !stalled && dropped_by_pings(&error) => {
                flight.failed(FailKind::Timeout, PINGS_GAVE_UP);
                stalled = true;
            }
            Some(Err(error)) => {
                suspect(dns, request);
                let text = described(&error);
                let kind = fail::of_wreq(&error);
                flight.failed(kind, text.clone());
                return (Head::failed(net_kind(kind), text), Vec::new(), None);
            }
            Some(Ok(response)) => {
                let measured = !stalled && !request.long_poll;
                break (response, flight, measured.then(|| asked.elapsed()));
            }
        }
    };
    let status = response.status();
    let head = Head::Answer {
        status: status.as_u16(),
        status_text: status.canonical_reason().unwrap_or_default().to_string(),
        headers: incoming(response.headers()),
        url: response.uri().to_string(),
        stalled,
    };
    match read_body(response, deadline, body_stall).await {
        Ok(body) => {
            flight.answered(status.as_u16(), body.len() as u64);
            (head, body, answered_in)
        }
        Err(message) => {
            flight.cut(FailKind::Body, message.clone(), status.as_u16());
            (
                Head::failed(NetKind::Body, message),
                Vec::new(),
                answered_in,
            )
        }
    }
}

async fn read_body(
    response: wreq::Response,
    deadline: Option<tokio::time::Instant>,
    body_stall: Duration,
) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    let mut chunks = std::pin::pin!(response.bytes_stream());
    loop {
        let stall_at = tokio::time::Instant::now() + body_stall;
        let until = deadline.map_or(stall_at, |at| at.min(stall_at));
        match tokio::time::timeout_at(until, chunks.next()).await {
            Err(_) if until < stall_at => {
                return Err("timed out while reading the body".to_string());
            }
            Err(_) => return Err("the body stalled".to_string()),
            Ok(Some(Err(error))) => return Err(described(&error)),
            Ok(None) => return Ok(body),
            Ok(Some(Ok(chunk))) => body.extend_from_slice(&chunk),
        }
    }
}

async fn within<F: Future>(deadline: Option<tokio::time::Instant>, work: F) -> Option<F::Output> {
    match deadline {
        Some(at) => tokio::time::timeout_at(at, work).await.ok(),
        None => Some(work.await),
    }
}

fn suspect(dns: &Fallback, request: &FetchRequest) {
    if let Some(host) = host_of(&request.url) {
        dns.suspect(&host);
    }
}

fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
}

fn dropped_by_pings(error: &wreq::Error) -> bool {
    let mut cause = std::error::Error::source(error);
    while let Some(current) = cause {
        if current.to_string().contains(PINGS_GAVE_UP) {
            return true;
        }
        cause = current.source();
    }
    false
}

fn described(error: &wreq::Error) -> String {
    let mut text = error.to_string();
    if let Some(uri) = error.uri() {
        text = text.replace(&format!(" for uri ({uri})"), "");
    }
    let mut cause = std::error::Error::source(error);
    while let Some(current) = cause {
        let part = current.to_string();
        if !text.contains(&part) {
            text.push_str(": ");
            text.push_str(&part);
        }
        cause = current.source();
    }
    text
}
