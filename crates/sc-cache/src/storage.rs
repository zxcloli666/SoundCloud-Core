use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sc_net::wreq::{Method, Response};
use sc_net::{Fail, Hop, Role, Tier};
use url::Url;

use crate::audio::file_len;
use crate::cache::Cache;
use crate::fsops::now_secs;
use crate::meta::{DownloadSource, PlaybackQuality};
use crate::progress::Reporter;
use crate::sync::lock;
use crate::write::DownloadError;

const COOLDOWN_SECS: u64 = 60;
const COOLDOWN_AFTER: u8 = 2;
const CONNECT_TIMEOUT: Duration = Duration::from_millis(3_000);
const HEADERS_TIMEOUT: Duration = Duration::from_millis(5_000);
const RELAY_HEADERS_TIMEOUT: Duration = Duration::from_secs(15);
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(10);
const FOLLOW: bool = false;

#[derive(Default)]
pub(crate) struct StorageCooldown {
    fails: u8,
    last_at: u64,
    dns_epoch: u64,
}

impl StorageCooldown {
    pub(crate) fn failed(&mut self, now: u64, dns_epoch: u64) {
        if dns_epoch != self.dns_epoch || now.saturating_sub(self.last_at) >= COOLDOWN_SECS {
            self.fails = 0;
        }
        self.fails = self.fails.saturating_add(1);
        self.last_at = now;
        self.dns_epoch = dns_epoch;
    }

    pub(crate) fn cooling(&self, now: u64, dns_epoch: u64) -> bool {
        dns_epoch == self.dns_epoch
            && self.fails >= COOLDOWN_AFTER
            && now.saturating_sub(self.last_at) < COOLDOWN_SECS
    }
}

enum Streamed {
    Saved(PathBuf),
    Answered,
    Unreachable,
}

pub(crate) struct StorageJob<'a> {
    pub target_dir: &'a Path,
    pub reporter: &'a Reporter,
    pub urls: Vec<&'a String>,
    pub quality: PlaybackQuality,
    pub start: Instant,
}

pub(crate) fn host_of(url: &str) -> Option<String> {
    Url::parse(url).ok()?.host_str().map(str::to_string)
}

impl Cache {
    pub(crate) fn storage_job<'a>(
        &self,
        target_dir: &'a Path,
        reporter: &'a Reporter,
        storage_urls: &'a [String],
        quality: PlaybackQuality,
        start: Instant,
    ) -> StorageJob<'a> {
        let mut urls: Vec<&String> = storage_urls.iter().collect();
        urls.sort_by_key(|url| {
            let healthy = host_of(url).is_none_or(|host| self.storage_host_available(&host));
            u8::from(!healthy)
        });
        StorageJob {
            target_dir,
            reporter,
            urls,
            quality,
            start,
        }
    }

    pub(crate) async fn try_storage_stream(&self, job: &StorageJob<'_>) -> Option<PathBuf> {
        for storage_url in &job.urls {
            let Some(host) = host_of(storage_url) else {
                continue;
            };
            if !self.storage_host_available(&host) {
                continue;
            }
            let mut epoch = self.net.dns().epoch();
            let mut streamed = self.stream_hops(job, storage_url, &host).await;
            if matches!(streamed, Streamed::Unreachable)
                && self.net.dns().changed_since(&host, epoch).await
            {
                epoch = self.net.dns().epoch();
                streamed = self.stream_hops(job, storage_url, &host).await;
            }
            match streamed {
                Streamed::Saved(path) => return Some(path),
                Streamed::Unreachable => self.mark_storage_host_failed(&host, epoch),
                Streamed::Answered => {}
            }
        }
        None
    }

    async fn stream_hops(&self, job: &StorageJob<'_>, storage_url: &str, host: &str) -> Streamed {
        let urn = job.reporter.urn();
        let edge = self.net.edge();
        let mut transport_ok = false;
        for (index, hop) in edge.plan(storage_url).into_iter().enumerate() {
            let response = match self.storage_get(&hop, Role::of_index(index)).await {
                Ok(response) => response,
                Err(fail) => {
                    edge.note_hop(&hop, false);
                    self.net.relay_speed().failed(&hop);
                    tracing::warn!(
                        "[TrackCache] storage {} failed for {urn}: {fail}",
                        hop.tier_label()
                    );
                    continue;
                }
            };
            if !edge.hop_ok(&hop, &response) {
                continue;
            }
            transport_ok = true;
            let status = response.status();
            edge.note_hop(&hop, status.as_u16() < 500);
            if status.is_success() {
                self.mark_storage_host_ok(host);
                tracing::info!(
                    "[TrackCache] {urn} storage stream ({host} via {})",
                    hop.tier_label()
                );
                let written = self
                    .write_response(
                        job.target_dir,
                        job.reporter,
                        response,
                        &hop,
                        job.quality,
                        DownloadSource::Storage,
                    )
                    .await;
                match written {
                    Ok(path) => {
                        let bytes = file_len(&path);
                        edge.note_hop_delivered(&hop, bytes);
                        tracing::info!(
                            "[TrackCache] downloaded {urn} via storage stream, {} KB in {}ms",
                            bytes / 1024,
                            job.start.elapsed().as_millis()
                        );
                        return Streamed::Saved(path);
                    }
                    Err(DownloadError::Fatal(error)) => {
                        tracing::warn!("[TrackCache] storage write failed for {urn}: {error}");
                    }
                    Err(DownloadError::Retryable(error)) => {
                        edge.note_hop(&hop, false);
                        tracing::warn!("[TrackCache] storage download failed for {urn}: {error}");
                    }
                }
            } else if matches!(status.as_u16(), 404 | 410) {
                break;
            } else {
                tracing::warn!("[TrackCache] storage HTTP {status} for {urn} ({host})");
            }
        }
        if transport_ok {
            Streamed::Answered
        } else {
            Streamed::Unreachable
        }
    }

    async fn storage_get(&self, hop: &Hop, role: Role) -> Result<Response, Fail> {
        let headers = match hop.tier {
            Tier::Relay => RELAY_HEADERS_TIMEOUT,
            _ => HEADERS_TIMEOUT,
        };
        let (request, flight) =
            self.net
                .tracer()
                .begin(self.net.media_client(), Method::GET, hop, role, "storage");
        let host = host_of(&hop.url).filter(|_| !self.net.is_proxied(&hop.url));
        if let Some(host) = host {
            let budget = if self.net.dns().trusts(&host) {
                CONNECT_TIMEOUT
            } else {
                RESOLVE_TIMEOUT
            };
            if let Err(fail) = self.net.dns().ready(&host, budget).await {
                flight.failed(fail.kind, fail.to_string());
                return Err(fail);
            }
        }
        let sent = self.net.pro().send(request, FOLLOW);
        match tokio::time::timeout(headers, sent).await {
            Ok(Ok(response)) => {
                flight.answered(response.status().as_u16(), 0);
                Ok(response)
            }
            Ok(Err(error)) => {
                let fail = Fail::of_wreq(&error);
                flight.failed(fail.kind, error.to_string());
                Err(fail)
            }
            Err(_) => {
                let fail = Fail::timeout_after(headers.as_millis() as u32);
                flight.failed(fail.kind, fail.to_string());
                Err(fail)
            }
        }
    }

    pub(crate) fn storage_host_available(&self, host: &str) -> bool {
        let epoch = self.net.dns().epoch();
        lock(&self.storage_cooldowns)
            .get(host)
            .is_none_or(|cooldown| !cooldown.cooling(now_secs(), epoch))
    }

    pub(crate) fn mark_storage_host_failed(&self, host: &str, dns_epoch: u64) {
        lock(&self.storage_cooldowns)
            .entry(host.to_string())
            .or_default()
            .failed(now_secs(), dns_epoch);
    }

    pub(crate) fn mark_storage_host_ok(&self, host: &str) {
        lock(&self.storage_cooldowns).remove(host);
    }
}

#[cfg(test)]
mod tests {
    use super::StorageCooldown;

    #[test]
    fn one_failed_attempt_does_not_cool_the_host() {
        let mut cooldown = StorageCooldown::default();
        cooldown.failed(1_000, 0);
        assert!(!cooldown.cooling(1_000, 0));
    }

    #[test]
    fn two_failed_attempts_cool_it_for_a_minute() {
        let mut cooldown = StorageCooldown::default();
        cooldown.failed(1_000, 0);
        cooldown.failed(1_010, 0);
        assert!(cooldown.cooling(1_010, 0));
        assert!(cooldown.cooling(1_069, 0));
    }

    #[test]
    fn an_old_failure_does_not_count() {
        let mut cooldown = StorageCooldown::default();
        cooldown.failed(1_000, 0);
        cooldown.failed(1_060, 0);
        assert!(!cooldown.cooling(1_060, 0));
        cooldown.failed(1_061, 0);
        assert!(cooldown.cooling(1_061, 0));
    }

    #[test]
    fn cooling_ends_after_the_window() {
        let mut cooldown = StorageCooldown::default();
        cooldown.failed(1_000, 0);
        cooldown.failed(1_001, 0);
        assert!(!cooldown.cooling(1_061, 0));
    }

    #[test]
    fn a_new_dns_answer_lifts_the_cooldown() {
        let mut cooldown = StorageCooldown::default();
        cooldown.failed(1_000, 0);
        cooldown.failed(1_000, 0);
        assert!(cooldown.cooling(1_000, 0));
        assert!(!cooldown.cooling(1_000, 1));
    }

    #[test]
    fn failures_under_an_older_dns_answer_do_not_add_up() {
        let mut cooldown = StorageCooldown::default();
        cooldown.failed(1_000, 0);
        cooldown.failed(1_001, 1);
        assert!(!cooldown.cooling(1_001, 1));
        cooldown.failed(1_002, 1);
        assert!(cooldown.cooling(1_002, 1));
    }
}
