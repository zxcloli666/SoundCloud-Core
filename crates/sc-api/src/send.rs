use std::time::Duration;

use sc_net::trace::new_trace;
use sc_net::{FetchRequest, NetFailure, NetKind, Tier};
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::time::Instant;

use crate::api::Api;
use crate::call::Call;
use crate::error::{self, ApiError};
use crate::event::{ApiEvent, Refusal};
use crate::hosts::HostVerdict;
use crate::pacing;
use crate::route::{self, DOWN_HOST_BUDGET, Host, SUBSCRIPTION_PATH};
use crate::stream::Live;

const SESSION_HEADER: &str = "x-session-id";
const LOGGED_BODY: usize = 300;

type Done = Option<Result<Answer, ApiError>>;

pub(crate) struct Trip<'a> {
    pub(crate) call: &'a Call,
    pub(crate) stall: Option<Duration>,
    trace: String,
    token: Option<String>,
    premium: bool,
    last_error: Option<ApiError>,
    main_refused: bool,
    rejection: Option<ApiError>,
}

pub(crate) struct Answer {
    pub(crate) status: u16,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
    pub(crate) took: Duration,
    pub(crate) live: Option<Live>,
}

impl Api {
    pub async fn call<T: DeserializeOwned>(&self, call: Call) -> Result<T, ApiError> {
        let answer = self.send(&call, None).await?;
        decode(&answer.body)
    }

    pub(crate) async fn send(
        &self,
        call: &Call,
        stall: Option<Duration>,
    ) -> Result<Answer, ApiError> {
        let session = self.session();
        let hosts = self
            .book()
            .facts(Instant::now(), session.as_ref())
            .hosts(&call.path);
        let mut trip = Trip {
            call,
            stall,
            trace: new_trace(),
            token: session.as_ref().map(|session| session.token.clone()),
            premium: session.as_ref().is_some_and(|session| session.premium),
            last_error: None,
            main_refused: false,
            rejection: None,
        };
        let result = self.across(&mut trip, &hosts).await;
        if let Err(error) = &result
            && reportable(call, error)
        {
            tracing::error!(trace = %trip.trace, path = %call.path, "[Api] request failed: {error}");
            let path = call
                .path
                .split('?')
                .next()
                .unwrap_or(&call.path)
                .to_string();
            self.emit(ApiEvent::RequestFailed {
                service: "api".to_string(),
                path,
                class: error_class(error).to_string(),
                message: error.to_string(),
                trace: trip.trace.clone(),
            });
        }
        result
    }

    async fn across(&self, trip: &mut Trip<'_>, hosts: &[Host]) -> Result<Answer, ApiError> {
        let base_budget = trip
            .call
            .timeout
            .unwrap_or_else(|| route::budget(&trip.call.path));
        for (at, &host) in hosts.iter().enumerate() {
            let last = at + 1 == hosts.len();
            let budget = self.host_budget(trip.call, host, base_budget);
            let down = self.book().verdict(host) == HostVerdict::Down;
            let limit = if down || trip.rejection.is_some() {
                budget.min(DOWN_HOST_BUDGET)
            } else {
                budget
            };
            let started = Instant::now();
            let tried = self.attempt(trip, host, limit).await;
            let took = started.elapsed();
            let done = match tried {
                Ok(answer) => self.answered(trip, host, last, Answer { took, ..answer }),
                Err(error) => self.failed(trip, host, last, error, took),
            };
            if let Some(result) = done {
                return result;
            }
        }
        Err(trip.last_error.take().unwrap_or_else(|| ApiError::Net {
            kind: NetKind::Other,
            message: "no host to ask".to_string(),
        }))
    }

    fn host_budget(&self, call: &Call, host: Host, default: Duration) -> Duration {
        let Some(pro) = call.pro_timeout else {
            return default;
        };
        let url = url_of(self.base(host), call);
        let starts_pro = self
            .0
            .net
            .edge()
            .plan(&url)
            .first()
            .is_some_and(|hop| hop.tier == Tier::Pro);
        if starts_pro { pro } else { default }
    }

    pub(crate) fn request(&self, trip: &Trip<'_>, host: Host, limit: Duration) -> FetchRequest {
        let call = trip.call;
        let mut headers = call.headers.clone();
        if let Some(token) = &trip.token
            && !call.has_header(SESSION_HEADER)
        {
            headers.push((SESSION_HEADER.to_string(), token.clone()));
        }
        if call.body.is_some() && !call.has_header("content-type") {
            headers.push(("content-type".to_string(), "application/json".to_string()));
        }
        FetchRequest {
            id: self.next_id(),
            url: url_of(self.base(host), call),
            method: call.method.to_string(),
            headers,
            body: call.body.clone().map(Into::into),
            timeout_ms: Some(limit.as_millis() as u64),
            route: None,
            long_poll: call.long_poll,
            trace: Some(trip.trace.clone()),
        }
    }

    fn answered(&self, trip: &mut Trip<'_>, host: Host, last: bool, answer: Answer) -> Done {
        let call = trip.call;
        let status = answer.status;
        let error = (!(200..300).contains(&status)).then(|| ApiError::Status {
            status,
            body: String::from_utf8_lossy(&answer.body).into_owned(),
            retry_after: error::retry_after(&answer.headers),
        });
        let served = status < 500
            || error
                .as_ref()
                .is_some_and(|error| error.quiet() || error.refresh_pending());
        if served {
            self.mark_healthy(host);
        } else {
            let shed = error.as_ref().and_then(ApiError::shed);
            self.mark_unhealthy(
                host,
                shed.map(|seconds| pacing::retry_after(seconds, fastrand::f64())),
            );
        }
        if host == Host::Main
            && route::bad_main_sample(&call.path, served, answer.took, call.long_poll)
        {
            self.note_main_bad();
        }
        if host == Host::Main || trip.premium {
            self.confirm_online();
        }
        let Some(error) = error else {
            if trip.main_refused && host != Host::Main {
                tracing::info!(
                    "[Host] main refused {}, star served the same session: moving to star",
                    call.label()
                );
                self.mark_main_degraded();
            }
            self.note_success(trip.token.is_some());
            return Some(Ok(answer));
        };
        self.refused(trip, host, last, error)
    }

    fn refused(&self, trip: &mut Trip<'_>, host: Host, last: bool, error: ApiError) -> Done {
        let call = trip.call;
        let status = error.status().unwrap_or_default();
        let star_deny = host == Host::Star && status == 403;
        if star_deny && call.path != SUBSCRIPTION_PATH {
            self.emit(ApiEvent::PremiumSuspect);
        }
        if call.silent.contains(&status) || error.quiet() || error.refresh_pending() {
            return Some(Err(error));
        }
        if status == 401 && trip.rejection.is_none() {
            trip.rejection = Some(error.clone());
        }
        if !last
            && route::fails_over(status)
            && route::replayable(&call.path, &call.method, status, error.body())
        {
            tracing::info!(
                "[Host] {}: {} -> {status}, trying the next host",
                call.label(),
                host.label()
            );
            trip.main_refused |= host == Host::Main;
            trip.last_error = Some(error);
            return None;
        }
        let verdict = match &trip.rejection {
            Some(rejection) if star_deny => rejection.clone(),
            _ => error.clone(),
        };
        tracing::warn!(
            "[Api] HTTP {} {} on {}: {}",
            verdict.status().unwrap_or_default(),
            call.label(),
            host.label(),
            short(verdict.body())
        );
        if verdict.rate_limited() {
            self.note_rate_limit();
            return Some(Err(verdict));
        }
        if verdict.status() == Some(401) {
            self.note_rejected();
            return Some(Err(verdict));
        }
        if !star_deny && !call.quiet && self.shows(call, status) {
            self.emit(ApiEvent::Refused(Refusal::of(call, status, &error)));
        }
        Some(Err(error))
    }

    fn shows(&self, call: &Call, status: u16) -> bool {
        if status >= 500 {
            return self.book().main != HostVerdict::Down;
        }
        status >= 400 && status != 401 && !call.reads()
    }

    fn failed(
        &self,
        trip: &mut Trip<'_>,
        host: Host,
        last: bool,
        failure: NetFailure,
        took: Duration,
    ) -> Done {
        let kind = failure.kind;
        let error = ApiError::Net {
            kind,
            message: failure.message,
        };
        if kind == NetKind::Aborted {
            return Some(Err(error));
        }
        self.mark_unhealthy(host, None);
        if host == Host::Main {
            self.note_main_bad();
        }
        if kind == NetKind::Timeout {
            self.note_request_timeout();
        }
        let label = trip.call.label();
        if !last {
            tracing::info!(
                "[Host] {label}: {} did not answer, trying the next host",
                host.label()
            );
            trip.last_error = Some(error);
            return None;
        }
        tracing::warn!(
            "[Api] HTTP FAIL {label} on {} after {} ms: {error}",
            host.label(),
            took.as_millis()
        );
        if let Some(rejection) = trip.rejection.take() {
            tracing::info!(
                "[Host] {label}: no second opinion from {}, keeping the 401",
                host.label()
            );
            self.note_rejected();
            return Some(Err(rejection));
        }
        if unreachable(kind) {
            self.note_unreachable();
        }
        Some(Err(error))
    }
}

fn url_of(base: &str, call: &Call) -> String {
    let mut url = format!("{base}{}", call.path);
    if !call.query.is_empty() {
        let query = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(&call.query)
            .finish();
        url.push(if call.path.contains('?') { '&' } else { '?' });
        url.push_str(&query);
    }
    url
}

fn unreachable(kind: NetKind) -> bool {
    matches!(
        kind,
        NetKind::Timeout | NetKind::Dns | NetKind::Connect | NetKind::Tls | NetKind::Reset
    )
}

fn reportable(call: &Call, error: &ApiError) -> bool {
    let serious = match error {
        ApiError::Status { status, .. } => *status >= 500,
        ApiError::Net { kind, .. } => *kind != NetKind::Aborted,
        ApiError::Decode(_) => false,
    };
    serious && !call.path.starts_with("/diag/") && call.path != "/diag"
}

fn error_class(error: &ApiError) -> &'static str {
    match error {
        ApiError::Status { .. } => "ApiError",
        ApiError::Net { kind, .. } => match kind {
            NetKind::Timeout => "TimeoutError",
            NetKind::Dns => "DnsError",
            NetKind::Connect => "ConnectError",
            NetKind::Tls => "TlsError",
            NetKind::Reset => "ResetError",
            NetKind::Body => "BodyError",
            NetKind::Aborted => "AbortError",
            NetKind::Other => "NetError",
        },
        ApiError::Decode(_) => "DecodeError",
    }
}

fn short(text: &str) -> &str {
    if text.len() <= LOGGED_BODY {
        return text;
    }
    let cut = (0..=LOGGED_BODY)
        .rev()
        .find(|at| text.is_char_boundary(*at))
        .unwrap_or(0);
    &text[..cut]
}

fn decode<T: DeserializeOwned>(body: &[u8]) -> Result<T, ApiError> {
    if body.is_empty() {
        return serde_json::from_value(Value::Null)
            .map_err(|error| ApiError::Decode(error.to_string()));
    }
    serde_json::from_slice(body).or_else(|error| {
        let text = Value::String(String::from_utf8_lossy(body).into_owned());
        serde_json::from_value(text).map_err(|_| ApiError::Decode(error.to_string()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_query_is_encoded_after_the_path() {
        let call = Call::get("/search").query("q", "a b&c").query("limit", 20);
        assert_eq!(
            url_of("https://api.scnative.dev", &call),
            "https://api.scnative.dev/search?q=a+b%26c&limit=20"
        );
        let more = Call::get("/tracks?ids=1").query("x", "y");
        assert_eq!(url_of("http://h", &more), "http://h/tracks?ids=1&x=y");
        assert_eq!(url_of("http://h", &Call::get("/me")), "http://h/me");
    }

    #[test]
    fn bodies_decode_as_json_or_as_text() {
        let number: u32 = decode(b"42").unwrap();
        assert_eq!(number, 42);
        let text: String = decode(b"plain words").unwrap();
        assert_eq!(text, "plain words");
        let nothing: Option<u32> = decode(b"").unwrap();
        assert_eq!(nothing, None);
        let unit: () = decode(b"").unwrap();
        assert_eq!(unit, ());
        assert!(matches!(decode::<u32>(b"nope"), Err(ApiError::Decode(_))));
    }

    #[test]
    fn logged_bodies_are_cut_on_a_char_boundary() {
        let long = "ж".repeat(400);
        let cut = short(&long);
        assert!(cut.len() <= LOGGED_BODY);
        assert!(long.starts_with(cut));
        assert_eq!(short("tiny"), "tiny");
    }
}
