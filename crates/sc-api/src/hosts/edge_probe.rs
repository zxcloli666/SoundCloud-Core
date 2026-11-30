use std::time::Duration;

use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use sc_net::edge::transport_failure;
use sc_net::{FetchRequest, Head, Hop, NetKind, Route};

use crate::api::Api;

const BACKUP_DELAY: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Answered(u16),
    Transport,
    Unreachable,
}

enum HopAnswer {
    Usable(u16),
    Transport,
    Silent,
}

impl Api {
    pub(crate) async fn edge_probe(&self, url: &str, hop_timeout: Duration) -> Outcome {
        let hops = self.0.net.edge().plan(url);
        if hops.is_empty() {
            return Outcome::Unreachable;
        }
        let trace = sc_net::trace::new_trace();
        let mut running = FuturesUnordered::new();
        running.push(self.probe_hop(&hops, 0, hop_timeout, &trace));
        let mut started = 1;
        let backup = tokio::time::sleep(BACKUP_DELAY);
        tokio::pin!(backup);
        let mut transport = false;
        loop {
            let backups_due = tokio::select! {
                Some((at, answer)) = running.next() => {
                    match answer {
                        HopAnswer::Usable(status) => return Outcome::Answered(status),
                        HopAnswer::Transport => transport = true,
                        HopAnswer::Silent => {}
                    }
                    at == 0
                }
                () = &mut backup, if started < hops.len() => true,
                else => false,
            };
            if backups_due && started < hops.len() {
                for at in started..hops.len() {
                    running.push(self.probe_hop(&hops, at, hop_timeout, &trace));
                }
                started = hops.len();
            }
            if running.is_empty() && started == hops.len() {
                break;
            }
        }
        if transport {
            Outcome::Transport
        } else {
            Outcome::Unreachable
        }
    }

    async fn probe_hop(
        &self,
        hops: &[Hop],
        at: usize,
        timeout: Duration,
        trace: &str,
    ) -> (usize, HopAnswer) {
        let hop = &hops[at];
        let request = FetchRequest {
            id: self.next_id(),
            url: hop.url.clone(),
            method: "GET".to_string(),
            headers: Vec::new(),
            body: None,
            timeout_ms: Some(timeout.as_millis() as u64),
            route: Some(Route {
                tier: hop.tier,
                origin: hop.origin.clone(),
                attempt: at.min(u8::MAX as usize) as u8,
                last: at + 1 == hops.len(),
            }),
            long_poll: false,
            trace: Some(trace.to_string()),
        };
        let answer = match self.0.net.fetch_hop(request).await.head {
            Head::Answer {
                status, headers, ..
            } => {
                let content_type = headers
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
                    .map_or("", |(_, value)| value.as_str());
                if transport_failure(hop.tier, status, content_type) {
                    HopAnswer::Transport
                } else {
                    HopAnswer::Usable(status)
                }
            }
            Head::Failed { error } if error.kind == NetKind::Body => HopAnswer::Transport,
            Head::Failed { .. } => HopAnswer::Silent,
        };
        (at, answer)
    }
}
