use std::time::Duration;

use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use sc_net::wreq::Response;
use sc_net::{Hop, Net, Role};

use super::route_http::{StorageErr, ask_progressive, parse_answer, send_api, storage_attempt};
use super::state::Gap;
use crate::cache::Cache;
use crate::meta::PlaybackQuality;
use crate::sources::failure::http_failure;
use crate::write::DownloadError;

const HEDGE_AFTER: Duration = Duration::from_secs(2);

pub(crate) enum Miss {
    Next(String),
    Stop(String),
    SlowHop,
}

pub(crate) struct Answer {
    pub hop: Option<Hop>,
    pub response: Response,
    pub start: u64,
    pub expected_len: Option<u64>,
    pub total: Option<u64>,
    pub supports_range: bool,
    pub quality: Option<PlaybackQuality>,
}

pub(crate) struct StorageHop {
    pub host: String,
    pub source_url: String,
    pub hop: Hop,
}

pub(crate) enum SourceRoute {
    Storage {
        cache: Cache,
        hops: Vec<StorageHop>,
        hop_index: usize,
        dns_epoch: u64,
    },
    Api {
        cache: Cache,
        urn: String,
        entry_url: String,
        session: Option<String>,
        requested: PlaybackQuality,
        hops: Vec<Hop>,
        hop_index: usize,
    },
    Progressive {
        net: Net,
        url: String,
    },
}

impl SourceRoute {
    pub(crate) fn has_alternate_hop(&self) -> bool {
        match self {
            Self::Storage { hops, .. } => hops.len() > 1,
            Self::Api { hops, .. } => hops.len() > 1,
            Self::Progressive { .. } => false,
        }
    }

    pub(crate) fn advance_hop(&mut self) -> bool {
        match self {
            Self::Storage {
                hops, hop_index, ..
            } => {
                if hops.len() > 1 {
                    *hop_index = (*hop_index + 1) % hops.len();
                    true
                } else {
                    false
                }
            }
            Self::Api {
                hops, hop_index, ..
            } => {
                if hops.len() > 1 {
                    *hop_index = (*hop_index + 1) % hops.len();
                    true
                } else {
                    false
                }
            }
            Self::Progressive { .. } => false,
        }
    }

    pub(crate) fn note_delivered(&self, hop: Option<&Hop>, bytes: u64) {
        let Some(hop) = hop else {
            return;
        };
        match self {
            Self::Storage { cache, .. } | Self::Api { cache, .. } => {
                cache.net.edge().note_hop_delivered(hop, bytes);
            }
            Self::Progressive { .. } => {}
        }
    }

    pub(crate) fn note_failed(&self, hop: Option<&Hop>) {
        let Some(hop) = hop else {
            return;
        };
        match self {
            Self::Storage { cache, .. } | Self::Api { cache, .. } => {
                cache.net.edge().note_hop(hop, false);
                cache.net.relay_speed().failed(hop);
            }
            Self::Progressive { .. } => {}
        }
    }

    pub(crate) async fn ask(&mut self, gap: &Gap, opened: bool) -> Result<Answer, Miss> {
        match self {
            Self::Storage { .. } => self.ask_storage(gap).await,
            Self::Api { .. } => self.ask_api(gap, opened).await,
            Self::Progressive { net, url } => ask_progressive(net, url, gap).await,
        }
    }

    async fn ask_storage(&mut self, gap: &Gap) -> Result<Answer, Miss> {
        let Self::Storage {
            cache,
            hops,
            hop_index,
            dns_epoch,
        } = self
        else {
            unreachable!()
        };
        if hops.is_empty() {
            return Err(Miss::Stop("no storage route".into()));
        }
        let order: Vec<usize> = (0..hops.len())
            .map(|offset| (*hop_index + offset) % hops.len())
            .collect();
        let mut iter = order.into_iter().enumerate();
        let mut asks = FuturesUnordered::new();
        let mut errors = Vec::new();
        let mut dead_urls: Vec<String> = Vec::new();
        let mut transport_ok = false;

        loop {
            if asks.is_empty() {
                let next = iter.find(|(_, idx)| !dead_urls.contains(&hops[*idx].source_url));
                let Some((attempt, idx)) = next else {
                    if !transport_ok {
                        let mut marked = Vec::new();
                        for item in hops.iter() {
                            if !marked.contains(&item.host) {
                                marked.push(item.host.clone());
                                cache.mark_storage_host_failed(&item.host, *dns_epoch);
                            }
                        }
                    }
                    let msg = if errors.is_empty() {
                        "storage unavailable".into()
                    } else {
                        errors.join("; ")
                    };
                    return Err(if transport_ok && dead_urls.len() == hops.len() {
                        Miss::Stop(msg)
                    } else {
                        Miss::Next(msg)
                    });
                };
                let item = &hops[idx];
                asks.push(storage_attempt(
                    cache,
                    idx,
                    &item.hop,
                    Role::of_index(attempt),
                    gap,
                ));
            }
            tokio::select! {
                Some((idx, outcome)) = asks.next() => match outcome {
                    Ok(answer) => {
                        cache.mark_storage_host_ok(&hops[idx].host);
                        *hop_index = idx;
                        return Ok(answer);
                    }
                    Err(StorageErr::NotFound(err)) => {
                        transport_ok = true;
                        dead_urls.push(hops[idx].source_url.clone());
                        errors.push(err);
                    }
                    Err(StorageErr::Fatal(err)) => return Err(Miss::Stop(err)),
                    Err(StorageErr::Retry { err, reached }) => {
                        transport_ok |= reached;
                        errors.push(err);
                    }
                },
                () = tokio::time::sleep(HEDGE_AFTER), if iter.len() > 0 => {
                    if let Some((_, idx)) = iter.find(|(_, idx)| !dead_urls.contains(&hops[*idx].source_url)) {
                        let item = &hops[idx];
                        asks.push(storage_attempt(cache, idx, &item.hop, Role::Hedge, gap));
                    }
                }
            }
        }
    }

    async fn ask_api(&mut self, gap: &Gap, opened: bool) -> Result<Answer, Miss> {
        let mut reminted = false;
        loop {
            let Self::Api {
                cache,
                urn,
                entry_url,
                session,
                requested,
                hops,
                hop_index,
            } = self
            else {
                unreachable!()
            };
            if hops.is_empty() {
                return Err(Miss::Stop("no audio route".into()));
            }
            let continuing = opened || *hop_index > 0;
            let order: Vec<usize> = (0..hops.len())
                .map(|offset| (*hop_index + offset) % hops.len())
                .collect();
            let mut need_remint = false;
            let mut last_err = String::from("no audio route");
            for (attempt, idx) in order.into_iter().enumerate() {
                let hop = &hops[idx];
                let response =
                    match send_api(cache, hop, Role::of_index(attempt), gap, session.as_deref())
                        .await
                    {
                        Ok(response) => response,
                        Err(err) => {
                            last_err = format!("{}: {err}", hop.tier_label());
                            continue;
                        }
                    };
                if !cache.net.edge().hop_ok(hop, &response) {
                    last_err = format!("{}: HTTP {}", hop.tier_label(), response.status());
                    continue;
                }
                cache.net.edge().note_hop(hop, true);
                let status = response.status();
                if (continuing || attempt > 0) && matches!(status.as_u16(), 401 | 403) {
                    if !reminted {
                        need_remint = true;
                        break;
                    }
                    return Err(Miss::Next(format!(
                        "ticket refused on the next route ({})",
                        status.as_u16()
                    )));
                }
                if !status.is_success() {
                    return Err(match http_failure(status, response).await {
                        DownloadError::Fatal(err) => Miss::Stop(err),
                        DownloadError::Retryable(err) => Miss::Next(err),
                    });
                }
                let served = response
                    .headers()
                    .get("x-audio-quality")
                    .and_then(|value| value.to_str().ok())
                    .and_then(PlaybackQuality::parse)
                    .unwrap_or(*requested);
                let answer = parse_answer(response, gap, Some(hop.clone()), Some(served))?;
                *hop_index = idx;
                return Ok(answer);
            }
            if need_remint {
                reminted = true;
                let fresh_url = cache
                    .open_stream_with_retry(entry_url, session.as_deref(), urn)
                    .await
                    .map_err(|err| match err {
                        DownloadError::Fatal(err) => Miss::Stop(err),
                        DownloadError::Retryable(err) => Miss::Next(err),
                    })?;
                *hops = cache.net.edge().audio_plan(&fresh_url);
                *hop_index = 0;
                continue;
            }
            return Err(Miss::Next(last_err));
        }
    }
}
