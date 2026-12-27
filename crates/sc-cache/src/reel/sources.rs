use std::sync::Arc;
use std::time::Duration;

use futures_util::future::{BoxFuture, FutureExt, select_all};

use super::fetch::open_http_reel;
use super::hls::{open_encrypted_hls_reel, open_hls_reel};
use super::ladder::LiveLadder;
use super::route::{SourceRoute, StorageHop};
use super::state::AudioReel;
use super::stream::AudioStream;
use crate::bases::{quality_from_url, tier_url};
use crate::cache::Cache;
use crate::meta::{DownloadSource, PlaybackQuality};
use crate::sources::anon::AnonTarget;
use crate::sources::direct::{Candidate, fetch_candidates, pick_for};
use crate::sources::failure::{Miss, refused_by_both, refused_for};
use crate::storage::host_of;
use crate::write::DownloadError;

const RETRY_DELAY: Duration = Duration::from_millis(600);

impl Cache {
    pub(crate) async fn open_storage_live(&self, ladder: &LiveLadder<'_>) -> Option<AudioStream> {
        let mut urls: Vec<&String> = ladder.storage_urls.iter().collect();
        urls.sort_by_key(|url| {
            let healthy = host_of(url).is_none_or(|host| self.storage_host_available(&host));
            u8::from(!healthy)
        });
        let mut hops = Vec::new();
        for url in urls {
            let Some(host) = host_of(url) else {
                continue;
            };
            if !self.storage_host_available(&host) {
                continue;
            }
            for hop in self.net.edge().plan(url) {
                hops.push(StorageHop {
                    host: host.clone(),
                    source_url: url.clone(),
                    hop,
                });
            }
        }
        if hops.is_empty() {
            return None;
        }
        let dns_epoch = self.net.dns().epoch();
        let reel = self.make_reel(ladder, ladder.stored, DownloadSource::Storage);
        let route = SourceRoute::Storage {
            cache: self.clone(),
            hops,
            hop_index: 0,
            dns_epoch,
        };
        open_http_reel(
            reel,
            route,
            ladder.reporter.clone(),
            ladder.receiving.clone(),
        )
        .await
        .ok()
    }

    pub(crate) async fn try_anon_live(
        &self,
        ladder: &LiveLadder<'_>,
    ) -> Result<Option<AudioStream>, String> {
        let urn = ladder.reporter.urn();
        let Some(targets) = self.anon.resolve_targets(urn).await? else {
            return Ok(None);
        };
        let mut last_err = None;
        for target in targets {
            let reel = self.make_reel(ladder, PlaybackQuality::Sq, DownloadSource::Anon);
            let opened = match target {
                AnonTarget::Progressive(url) => {
                    let route = SourceRoute::Progressive {
                        net: self.net.clone(),
                        url,
                    };
                    open_http_reel(
                        reel,
                        route,
                        ladder.reporter.clone(),
                        ladder.receiving.clone(),
                    )
                    .await
                }
                AnonTarget::Hls(url) => {
                    open_hls_reel(
                        self.net.media_client().clone(),
                        url,
                        reel,
                        ladder.reporter.clone(),
                        ladder.receiving.clone(),
                    )
                    .await
                }
            };
            match opened {
                Ok(stream) => {
                    self.anon.record_live_outcome(true);
                    return Ok(Some(stream));
                }
                Err(err) => last_err = Some(err),
            }
        }
        if let Some(err) = last_err {
            self.anon.record_live_outcome(false);
            return Err(err);
        }
        Ok(None)
    }

    pub(crate) async fn try_direct_live(
        &self,
        ladder: &LiveLadder<'_>,
        tier: PlaybackQuality,
        download_urls: &[String],
    ) -> Result<AudioStream, Miss> {
        if download_urls.is_empty() {
            return Err(Miss::unasked("no download_urls"));
        }
        let candidates = ladder
            .candidates_at(tier)
            .get_or_try_init(|| fetch_candidates(&self.net, download_urls, ladder.session_id))
            .await?;
        let picked: Vec<&Candidate> = pick_for(candidates, tier)
            .into_iter()
            .filter(|candidate| self.decryptor.is_some() || candidate.kind_score() < 2)
            .collect();
        for candidate in picked {
            let quality = candidate.playback_quality();
            let reel = self.make_reel(ladder, quality, DownloadSource::Direct);
            if let Ok(stream) = self.open_candidate_live(candidate, reel, ladder).await {
                return Ok(stream);
            }
        }
        Err(format!("direct: nothing at {}", tier.label()).into())
    }

    async fn open_candidate_live(
        &self,
        candidate: &Candidate,
        reel: Arc<AudioReel>,
        ladder: &LiveLadder<'_>,
    ) -> Result<AudioStream, String> {
        match candidate {
            Candidate::Progressive { url, .. } => {
                let route = SourceRoute::Progressive {
                    net: self.net.clone(),
                    url: url.clone(),
                };
                open_http_reel(
                    reel,
                    route,
                    ladder.reporter.clone(),
                    ladder.receiving.clone(),
                )
                .await
            }
            Candidate::Hls { manifest_url, .. } => {
                open_hls_reel(
                    self.net.media_client().clone(),
                    manifest_url.clone(),
                    reel,
                    ladder.reporter.clone(),
                    ladder.receiving.clone(),
                )
                .await
            }
            Candidate::EncryptedHls {
                init_base64,
                segments,
                key_base64,
                ..
            } => {
                let decryptor = self
                    .decryptor
                    .clone()
                    .ok_or_else(|| "no decryptor".to_string())?;
                open_encrypted_hls_reel(
                    self.net.clone(),
                    decryptor,
                    init_base64.clone(),
                    segments.clone(),
                    key_base64.clone(),
                    reel,
                    ladder.reporter.clone(),
                    ladder.receiving.clone(),
                )
                .await
            }
        }
    }

    pub(crate) async fn try_api_live(
        &self,
        ladder: &LiveLadder<'_>,
        tier: PlaybackQuality,
    ) -> Result<AudioStream, Miss> {
        if ladder.urls.is_empty() {
            return Err(Miss::unasked("no /stream URLs"));
        }
        let mut pending: Vec<BoxFuture<'_, Result<AudioStream, String>>> = ladder
            .urls
            .iter()
            .map(|url| {
                let url = tier_url(url, tier);
                async move { self.open_api_with_retries(ladder, &url).await }.boxed()
            })
            .collect();
        let mut last_err = String::from("api: all URLs failed");
        let mut refused = Some(Duration::ZERO);
        while !pending.is_empty() {
            let (result, _, remaining) = select_all(pending).await;
            pending = remaining;
            match result {
                Ok(stream) => return Ok(stream),
                Err(err) => {
                    refused = refused_by_both(refused, refused_for(&err));
                    last_err = err;
                }
            }
        }
        Err(Miss {
            err: last_err,
            refused,
        })
    }

    async fn open_api_with_retries(
        &self,
        ladder: &LiveLadder<'_>,
        url: &str,
    ) -> Result<AudioStream, String> {
        let mut attempt = 0;
        loop {
            match self.open_api_once(ladder, url).await {
                Ok(stream) => return Ok(stream),
                Err(DownloadError::Fatal(err)) => return Err(err),
                Err(DownloadError::Retryable(err)) if attempt == 1 => return Err(err),
                Err(DownloadError::Retryable(_)) => {
                    attempt += 1;
                    tokio::time::sleep(RETRY_DELAY).await;
                }
            }
        }
    }

    async fn open_api_once(
        &self,
        ladder: &LiveLadder<'_>,
        url: &str,
    ) -> Result<AudioStream, DownloadError> {
        let stream_url = self
            .open_stream_with_retry(url, ladder.session_id, ladder.reporter.urn())
            .await?;
        let hops = self.net.edge().audio_plan(&stream_url);
        let requested = quality_from_url(url);
        let reel = self.make_reel(ladder, requested, DownloadSource::Api);
        let route = SourceRoute::Api {
            cache: self.clone(),
            urn: ladder.reporter.urn().to_string(),
            entry_url: url.to_string(),
            session: ladder.session_id.map(str::to_string),
            requested,
            hops,
            hop_index: 0,
        };
        open_http_reel(
            reel,
            route,
            ladder.reporter.clone(),
            ladder.receiving.clone(),
        )
        .await
        .map_err(|err| {
            if refused_for(&err).is_some() || err == "Invalid audio data" {
                DownloadError::Fatal(err)
            } else {
                DownloadError::Retryable(err)
            }
        })
    }
}
