use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use bytes::Bytes;
use sc_chat::{Tier, Transport, TransportError, TransportRequest, TransportResponse, async_trait};
use sc_net::edge::transport_failure;
use sc_net::{FetchRequest, FetchResponse, Head, Hop, Net, NetKind, Route};
use tokio::time::Instant;

pub const ANSWER_MAX: usize = 2 * 1024 * 1024;

const FIRST_ID: u32 = 0xC000_0000;
const OCTET_STREAM: &str = "application/octet-stream";

pub struct NetTransport {
    net: Net,
    url: String,
    next_id: AtomicU32,
}

impl NetTransport {
    pub fn new(net: Net, url: impl Into<String>) -> Self {
        Self {
            net,
            url: url.into(),
            next_id: AtomicU32::new(FIRST_ID),
        }
    }

    fn hops(&self, tier: Tier) -> Vec<Hop> {
        self.net
            .edge()
            .plan(&self.url)
            .into_iter()
            .filter(|hop| chat_tier(hop.tier) == tier)
            .collect()
    }

    async fn post(
        &self,
        hop: &Hop,
        at: usize,
        last: bool,
        request: &TransportRequest,
        left: Duration,
    ) -> FetchResponse {
        let fetch = FetchRequest {
            id: self.next_id.fetch_add(1, Ordering::Relaxed),
            url: hop.url.clone(),
            method: "POST".to_owned(),
            headers: vec![("content-type".to_owned(), OCTET_STREAM.to_owned())],
            body: Some(Bytes::from(request.envelope.clone())),
            timeout_ms: Some(left.as_millis() as u64),
            route: Some(Route {
                tier: hop.tier,
                origin: hop.origin.clone(),
                attempt: at.min(u8::MAX as usize) as u8,
                last,
            }),
            long_poll: request.long_poll,
            trace: None,
        };
        self.net.fetch_hop(fetch).await
    }

    fn note(&self, hop: &Hop, ok: bool) {
        if !hop.origin.is_empty() {
            self.net.edge().note_hop(hop, ok);
        }
    }
}

#[async_trait]
impl Transport for NetTransport {
    fn tiers(&self) -> Vec<Tier> {
        let mut tiers = Vec::new();
        for hop in self.net.edge().plan(&self.url) {
            let tier = chat_tier(hop.tier);
            if !tiers.contains(&tier) {
                tiers.push(tier);
            }
        }
        tiers
    }

    async fn exchange(
        &self,
        request: TransportRequest,
    ) -> Result<TransportResponse, TransportError> {
        let deadline = Instant::now() + Duration::from_millis(request.timeout_ms);
        let hops = self.hops(request.tier);
        let mut failure = TransportError::Unreachable;
        for (at, hop) in hops.iter().enumerate() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(TransportError::Timeout);
            }
            let last = at + 1 == hops.len();
            let posted =
                tokio::time::timeout_at(deadline, self.post(hop, at, last, &request, left)).await;
            let Ok(response) = posted else {
                self.note(hop, false);
                return Err(TransportError::Timeout);
            };
            match answer(hop, response) {
                Ok(answer) => {
                    self.note(hop, true);
                    return Ok(answer);
                }
                Err(TransportError::Timeout) => {
                    self.note(hop, false);
                    return Err(TransportError::Timeout);
                }
                Err(error) => {
                    self.note(hop, false);
                    failure = error;
                }
            }
        }
        Err(failure)
    }
}

fn answer(hop: &Hop, response: FetchResponse) -> Result<TransportResponse, TransportError> {
    let (status, headers) = match response.head {
        Head::Failed { error } => {
            return Err(match error.kind {
                NetKind::Timeout => TransportError::Timeout,
                NetKind::Aborted => TransportError::Cancelled,
                NetKind::Body | NetKind::Other => TransportError::Other(error.message),
                NetKind::Dns | NetKind::Connect | NetKind::Tls | NetKind::Reset => {
                    TransportError::Unreachable
                }
            });
        }
        Head::Answer {
            status, headers, ..
        } => (status, headers),
    };
    let retry_after_ms = header(&headers, "retry-after").and_then(seconds_to_ms);
    let content_type = header(&headers, "content-type").unwrap_or_default();
    if lost_on_the_way(status, retry_after_ms) || transport_failure(hop.tier, status, content_type)
    {
        return Err(TransportError::Unreachable);
    }
    if response.body.len() > ANSWER_MAX {
        return Err(TransportError::Unreachable);
    }
    Ok(TransportResponse {
        status,
        body: response.body,
        retry_after_ms,
    })
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

pub(crate) fn lost_on_the_way(status: u16, retry_after_ms: Option<u64>) -> bool {
    match status {
        421 => true,
        502..=504 => retry_after_ms.is_none(),
        _ => false,
    }
}

pub(crate) fn seconds_to_ms(value: &str) -> Option<u64> {
    value
        .trim()
        .parse::<u64>()
        .ok()
        .map(|seconds| seconds.saturating_mul(1000))
}

fn chat_tier(tier: sc_net::Tier) -> Tier {
    match tier {
        sc_net::Tier::Direct => Tier::Direct,
        sc_net::Tier::Relay | sc_net::Tier::Vpn => Tier::Relay,
        sc_net::Tier::Pro => Tier::Pro,
    }
}

#[cfg(test)]
mod tests {
    use super::{lost_on_the_way, seconds_to_ms};

    #[test]
    fn a_gateway_answer_without_retry_after_is_lost_on_the_way() {
        assert!(lost_on_the_way(421, Some(1_000)));
        assert!(lost_on_the_way(502, None));
        assert!(lost_on_the_way(504, None));
        assert!(!lost_on_the_way(503, Some(2_000)));
        assert!(!lost_on_the_way(500, None));
        assert!(!lost_on_the_way(200, None));
    }

    #[test]
    fn retry_after_is_read_as_seconds() {
        assert_eq!(seconds_to_ms(" 3 "), Some(3_000));
        assert_eq!(seconds_to_ms("soon"), None);
    }
}
