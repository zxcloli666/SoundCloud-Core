use std::time::Duration;

use wreq::Method;

use super::exchange::perform;
use super::types::{FetchRequest, FetchResponse, Head, NetKind, Route};
use crate::dns::Fallback;
use crate::edge::{self, Edge, Hop, Tier};
use crate::pace::{Pace, PaceTracker};
use crate::pro::ProClient;
use crate::trace;
use crate::traced::Tracer;

const WEAK_BUDGET_MS: u64 = 5_000;
const FALLBACK_RESERVE_MS: u64 = 10_000;

#[allow(clippy::too_many_arguments)]
pub(crate) async fn perform_routed(
    quick: &wreq::Client,
    patient: &wreq::Client,
    fresh: &wreq::Client,
    pro: &ProClient,
    edge: &Edge,
    tracer: &Tracer,
    dns: &Fallback,
    pace: &PaceTracker,
    hops: Vec<Hop>,
    request: FetchRequest,
) -> FetchResponse {
    if hops.is_empty() {
        return FetchResponse::failed(NetKind::Other, format!("edge: no route to {}", request.url));
    }
    let trace_id = request
        .trace
        .clone()
        .filter(|id| trace::valid_trace(id))
        .unwrap_or_else(trace::new_trace);
    let weak_budget = request.timeout_ms.is_some_and(|ms| ms < WEAK_BUDGET_MS);
    let replayable = Method::from_bytes(request.method.to_ascii_uppercase().as_bytes())
        .is_ok_and(|method| matches!(method, Method::GET | Method::HEAD));
    let deadline = request
        .timeout_ms
        .map(|ms| tokio::time::Instant::now() + Duration::from_millis(ms));
    let mut last_failure = None;

    for (index, hop) in hops.iter().enumerate() {
        let is_last = index + 1 == hops.len();
        let hop_budget = match deadline {
            Some(until) => {
                let now = tokio::time::Instant::now();
                if now >= until {
                    break;
                }
                let remaining = until.saturating_duration_since(now).as_millis() as u64;
                if remaining == 0 {
                    break;
                }
                Some(hop_budget_ms(remaining, hops.len() - index))
            }
            None => None,
        };
        let hop_request = FetchRequest {
            id: request.id,
            url: hop.url.clone(),
            method: request.method.clone(),
            headers: request.headers.clone(),
            body: request.body.clone(),
            timeout_ms: hop_budget,
            route: Some(Route {
                tier: hop.tier,
                origin: hop.origin.clone(),
                attempt: index.min(u8::MAX as usize) as u8,
                last: is_last,
            }),
            long_poll: request.long_poll,
            trace: Some(trace_id.clone()),
        };
        let pooled = match pace.now() {
            Pace::Quick => quick,
            Pace::Patient => patient,
        };
        let (head, body) = perform(pooled, fresh, pro, tracer, dns, pace, hop_request).await;
        match &head {
            Head::Answer {
                status,
                headers,
                stalled,
                ..
            } => {
                let content_type = headers
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
                    .map(|(_, value)| value.as_str())
                    .unwrap_or("");
                if !edge::transport_failure(hop.tier, *status, content_type) {
                    let healthy = !(*stalled && hop.tier == Tier::Direct);
                    edge.note_hop(hop, healthy);
                    if healthy {
                        edge.note_hop_delivered(hop, body.len() as u64);
                    }
                    return FetchResponse { head, body };
                }
                edge.note_hop(hop, false);
                if is_last {
                    return FetchResponse::failed(
                        NetKind::Other,
                        format!(
                            "edge: {} answered {} (transport, not the application)",
                            hop.tier_label(),
                            status
                        ),
                    );
                }
            }
            Head::Failed { error } => {
                if error.kind == NetKind::Aborted {
                    return FetchResponse { head, body };
                }
                if !(weak_budget && error.kind == NetKind::Timeout) {
                    edge.note_hop_kind(hop, false, &format!("{:?}", error.kind).to_lowercase());
                }
                if error.kind == NetKind::Body && !replayable {
                    return FetchResponse { head, body };
                }
                last_failure = Some(FetchResponse { head, body });
            }
        }
    }

    last_failure.unwrap_or_else(|| {
        FetchResponse::failed(
            NetKind::Timeout,
            "edge: budget exhausted before any hop answered",
        )
    })
}

fn hop_budget_ms(remaining: u64, hops_left: usize) -> u64 {
    if hops_left <= 1 {
        return remaining;
    }
    let reserve = FALLBACK_RESERVE_MS.min(remaining / 3);
    remaining.saturating_sub(reserve).max(1)
}
