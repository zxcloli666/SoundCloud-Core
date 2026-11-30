use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::time::Duration;

use bytes::Bytes;
use regex::Regex;
use sc_model::track_id;
use sc_net::Net;
use serde::Deserialize;
use tokio::sync::{Mutex, RwLock};
use tokio::time::Instant;

use super::hls::{Progress, download_hls_full, download_progressive};
use crate::fsops::now_secs;

const SC_BASE_URL: &str = "https://soundcloud.com";
const SC_API_V2: &str = "https://api-v2.soundcloud.com";
const SC_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";
const PRESET_ORDER: [&str; 4] = ["mp3_1_0", "aac_160k", "opus_0_0", "abr_sq"];
const FAIL_THRESHOLD: u8 = 3;
const COOLDOWN_SECS: u64 = 300;
const CLIENT_ID_MIN_REFRESH: Duration = Duration::from_secs(30);
const RESOLVE_BUDGET: Duration = Duration::from_secs(15);
const HYDRATION_PATTERN: &str =
    r#""hydratable"\s*:\s*"apiClient"\s*,\s*"data"\s*:\s*\{\s*"id"\s*:\s*"([^"]+)""#;

#[derive(Debug, Deserialize)]
struct TranscodingFormat {
    protocol: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Transcoding {
    url: String,
    preset: Option<String>,
    snipped: Option<bool>,
    format: Option<TranscodingFormat>,
}

impl Transcoding {
    fn protocol(&self) -> Option<&str> {
        self.format.as_ref()?.protocol.as_deref()
    }

    fn progressive(&self) -> bool {
        self.protocol() == Some("progressive")
    }

    fn label(&self) -> &str {
        self.preset.as_deref().unwrap_or("?")
    }
}

#[derive(Debug, Deserialize)]
struct TrackMedia {
    transcodings: Option<Vec<Transcoding>>,
}

#[derive(Debug, Deserialize)]
struct ResolvedTrack {
    media: Option<TrackMedia>,
    track_authorization: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Resolved {
    url: String,
}

struct Media {
    transcodings: Vec<Transcoding>,
    authorization: Option<String>,
}

impl Media {
    fn of(track: ResolvedTrack) -> Self {
        Self {
            transcodings: track
                .media
                .and_then(|media| media.transcodings)
                .unwrap_or_default(),
            authorization: track.track_authorization,
        }
    }
}

struct ResolveBudget {
    left: Duration,
}

impl ResolveBudget {
    fn new() -> Self {
        Self {
            left: RESOLVE_BUDGET,
        }
    }

    fn is_spent(&self) -> bool {
        self.left.is_zero()
    }

    async fn spend<T>(
        &mut self,
        step: impl Future<Output = Result<T, String>>,
    ) -> Result<T, String> {
        let spent = || format!("resolve took over {}s", RESOLVE_BUDGET.as_secs());
        if self.is_spent() {
            return Err(spent());
        }
        let started = Instant::now();
        match tokio::time::timeout(self.left, step).await {
            Ok(result) => {
                self.left = self.left.saturating_sub(started.elapsed());
                result
            }
            Err(_) => {
                self.left = Duration::ZERO;
                Err(spent())
            }
        }
    }
}

pub(crate) struct Anon {
    net: Net,
    client_id: RwLock<Option<String>>,
    refresh_gate: Mutex<Option<Instant>>,
    fail_count: AtomicU8,
    cooldown_until: AtomicU64,
}

impl Anon {
    pub(crate) fn new(net: Net) -> Self {
        Self {
            net,
            client_id: RwLock::new(None),
            refresh_gate: Mutex::new(None),
            fail_count: AtomicU8::new(0),
            cooldown_until: AtomicU64::new(0),
        }
    }

    fn in_cooldown(&self) -> bool {
        self.cooldown_until.load(Ordering::Relaxed) > now_secs()
    }

    fn note_success(&self) {
        self.fail_count.store(0, Ordering::Relaxed);
        self.cooldown_until.store(0, Ordering::Relaxed);
    }

    fn note_failure(&self) {
        let count = self.fail_count.fetch_add(1, Ordering::Relaxed) + 1;
        if count >= FAIL_THRESHOLD {
            self.cooldown_until
                .store(now_secs() + COOLDOWN_SECS, Ordering::Relaxed);
            self.fail_count.store(0, Ordering::Relaxed);
            tracing::warn!("[SCAnon] circuit open, skipping anon for {COOLDOWN_SECS}s");
        }
    }

    pub(crate) async fn get_stream(
        &self,
        track_urn: &str,
        progress: Progress<'_>,
    ) -> Result<Option<Bytes>, String> {
        if self.in_cooldown() {
            return Ok(None);
        }
        let result = self.fetch_stream(track_urn, progress).await;
        match &result {
            Ok(Some(_)) => self.note_success(),
            Err(_) => self.note_failure(),
            Ok(None) => {}
        }
        result
    }

    async fn fetch_stream(
        &self,
        track_urn: &str,
        progress: Progress<'_>,
    ) -> Result<Option<Bytes>, String> {
        let Some(id) = track_id(track_urn) else {
            return Ok(None);
        };
        let mut budget = ResolveBudget::new();
        let mut media = self.media(&mut budget, id, "get track").await?;
        if media.transcodings.is_empty() {
            tracing::info!("[SCAnon] no transcodings for {id}, refreshing client_id");
            budget.spend(self.refresh_client_id()).await?;
            media = self.media(&mut budget, id, "retry get track").await?;
            if media.transcodings.is_empty() {
                tracing::info!("[SCAnon] still no transcodings for {id} after refresh");
                return Ok(None);
            }
        }
        match self.stream_from(&media, &mut budget, progress).await {
            Ok(found) => Ok(found),
            Err(error) => {
                tracing::warn!("[SCAnon] stream failed for {id}, refreshing client_id: {error}");
                budget.spend(self.refresh_client_id()).await?;
                let media = self.media(&mut budget, id, "retry get track").await?;
                if media.transcodings.is_empty() {
                    return Ok(None);
                }
                self.stream_from(&media, &mut budget, progress).await
            }
        }
    }

    async fn media(
        &self,
        budget: &mut ResolveBudget,
        id: &str,
        step: &str,
    ) -> Result<Media, String> {
        match budget.spend(self.track_by_id(id)).await {
            Ok(track) => Ok(Media::of(track)),
            Err(error) => {
                tracing::warn!("[SCAnon] {step} failed: {error}");
                Err(error)
            }
        }
    }

    async fn stream_from(
        &self,
        media: &Media,
        budget: &mut ResolveBudget,
        progress: Progress<'_>,
    ) -> Result<Option<Bytes>, String> {
        let ranked = ranked_transcodings(&media.transcodings);
        if ranked.is_empty() {
            return Ok(None);
        }
        let authorization = media.authorization.as_deref();
        let mut last_error: Option<String> = None;
        let mut only_resource_gone = true;
        for transcoding in ranked {
            let resolve = self.resolve_transcoding_url(&transcoding.url, authorization);
            let media_url = match budget.spend(resolve).await {
                Ok(url) => url,
                Err(error) => {
                    only_resource_gone &= looks_like_resource_gone(&error);
                    last_error = Some(format!("resolve {} failed: {error}", transcoding.label()));
                    if budget.is_spent() {
                        break;
                    }
                    continue;
                }
            };
            let client = self.net.media_client();
            let result = if transcoding.progressive() {
                download_progressive(client, &media_url, progress).await
            } else {
                download_hls_full(client, &media_url, progress).await
            };
            match result {
                Ok(data) => return Ok(Some(data)),
                Err(error) => {
                    only_resource_gone &= looks_like_resource_gone(&error);
                    last_error = Some(format!(
                        "{} ({}) failed: {error}",
                        transcoding.label(),
                        if transcoding.progressive() {
                            "progressive"
                        } else {
                            "hls"
                        },
                    ));
                }
            }
        }
        if only_resource_gone {
            return Ok(None);
        }
        Err(last_error.unwrap_or_else(|| "all anon transcodings failed".into()))
    }

    async fn client_id(&self) -> Result<String, String> {
        if let Some(id) = self.client_id.read().await.clone() {
            return Ok(id);
        }
        self.refresh_client_id().await
    }

    async fn refresh_client_id(&self) -> Result<String, String> {
        let mut gate = self.refresh_gate.lock().await;
        if gate.is_some_and(|last| last.elapsed() < CLIENT_ID_MIN_REFRESH) {
            return self
                .client_id
                .read()
                .await
                .clone()
                .ok_or_else(|| "client_id refresh failed recently".to_string());
        }
        *gate = Some(Instant::now());
        let client_id = self.fetch_client_id().await?;
        *self.client_id.write().await = Some(client_id.clone());
        tracing::info!("[SCAnon] refreshed public client_id");
        Ok(client_id)
    }

    async fn fetch_client_id(&self) -> Result<String, String> {
        let html = self
            .net
            .media_client()
            .get(SC_BASE_URL)
            .header("User-Agent", SC_USER_AGENT)
            .send()
            .await
            .map_err(|error| format!("fetch sc home: {error}"))?
            .text()
            .await
            .map_err(|error| format!("read sc home body: {error}"))?;
        client_id_from_hydration(&html)
            .ok_or_else(|| "Failed to extract SoundCloud client_id from page".to_string())
    }

    async fn track_by_id(&self, id: &str) -> Result<ResolvedTrack, String> {
        let client_id = self.client_id().await?;
        let target = format!("{SC_API_V2}/tracks/{id}?client_id={client_id}");
        match self.fetch_json::<ResolvedTrack>(&target).await {
            Ok(track) => Ok(track),
            Err(_) => {
                let fresh = self.refresh_client_id().await?;
                let retry = format!("{SC_API_V2}/tracks/{id}?client_id={fresh}");
                self.fetch_json(&retry).await
            }
        }
    }

    async fn resolve_transcoding_url(
        &self,
        transcoding_url: &str,
        authorization: Option<&str>,
    ) -> Result<String, String> {
        let client_id = self.client_id().await?;
        let target = transcoding_target(transcoding_url, &client_id, authorization);
        match self.fetch_json::<Resolved>(&target).await {
            Ok(resolved) => Ok(resolved.url),
            Err(_) => {
                let fresh = self.refresh_client_id().await?;
                let retry = transcoding_target(transcoding_url, &fresh, authorization);
                self.fetch_json::<Resolved>(&retry)
                    .await
                    .map(|resolved| resolved.url)
            }
        }
    }

    async fn fetch_json<T: serde::de::DeserializeOwned>(&self, url: &str) -> Result<T, String> {
        let response = self
            .net
            .media_client()
            .get(url)
            .header("User-Agent", SC_USER_AGENT)
            .send()
            .await
            .map_err(|error| format!("request: {error}"))?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("HTTP {status}"));
        }
        response
            .json::<T>()
            .await
            .map_err(|error| format!("decode: {error}"))
    }
}

fn ranked_transcodings(all: &[Transcoding]) -> Vec<&Transcoding> {
    let usable: Vec<&Transcoding> = all
        .iter()
        .filter(|item| {
            let encrypted = item.protocol().unwrap_or("").contains("encrypted");
            !encrypted && !item.snipped.unwrap_or(false) && !item.url.contains("/preview")
        })
        .collect();
    let mut ordered: Vec<&Transcoding> = Vec::with_capacity(usable.len());
    for progressive in [true, false] {
        for preset in PRESET_ORDER {
            let found = usable.iter().find(|item| {
                item.progressive() == progressive && item.preset.as_deref() == Some(preset)
            });
            if let Some(item) = found {
                ordered.push(item);
            }
        }
        for item in &usable {
            let known = ordered.iter().any(|known| std::ptr::eq(*known, *item));
            if item.progressive() == progressive && !known {
                ordered.push(item);
            }
        }
    }
    ordered
}

fn client_id_from_hydration(html: &str) -> Option<String> {
    static PATTERN: OnceLock<Option<Regex>> = OnceLock::new();
    let pattern = PATTERN.get_or_init(|| Regex::new(HYDRATION_PATTERN).ok());
    let captures = pattern.as_ref()?.captures(html)?;
    captures.get(1).map(|found| found.as_str().to_string())
}

fn looks_like_resource_gone(error: &str) -> bool {
    error.contains("404")
}

fn transcoding_target(
    transcoding_url: &str,
    client_id: &str,
    authorization: Option<&str>,
) -> String {
    let separator = if transcoding_url.contains('?') {
        "&"
    } else {
        "?"
    };
    let mut target = format!("{transcoding_url}{separator}client_id={client_id}");
    if let Some(authorization) = authorization.filter(|auth| !auth.is_empty()) {
        target.push_str("&track_authorization=");
        target.push_str(authorization);
    }
    target
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROGRESSIVE_URL: &str = "https://api-v2.soundcloud.com/media/soundcloud:tracks:2028682452/1dc4586b/stream/progressive";

    fn transcoding(url: &str, preset: &str, protocol: &str, snipped: bool) -> Transcoding {
        Transcoding {
            url: url.to_string(),
            preset: Some(preset.to_string()),
            snipped: Some(snipped),
            format: Some(TranscodingFormat {
                protocol: Some(protocol.to_string()),
            }),
        }
    }

    #[tokio::test]
    async fn a_stalled_resolve_spends_the_whole_budget_and_stops_the_next_one() {
        let mut budget = ResolveBudget {
            left: Duration::from_millis(50),
        };
        let stalled = budget
            .spend(std::future::pending::<Result<(), String>>())
            .await;
        assert!(stalled.is_err());
        assert!(budget.is_spent());
        assert!(budget.spend(async { Ok(()) }).await.is_err());
    }

    #[test]
    fn transcoding_target_includes_track_authorization() {
        assert_eq!(
            transcoding_target(PROGRESSIVE_URL, "CID", Some("AUTH")),
            format!("{PROGRESSIVE_URL}?client_id=CID&track_authorization=AUTH"),
        );
        assert_eq!(
            transcoding_target(PROGRESSIVE_URL, "CID", None),
            format!("{PROGRESSIVE_URL}?client_id=CID"),
        );
        assert_eq!(
            transcoding_target(PROGRESSIVE_URL, "CID", Some("")),
            transcoding_target(PROGRESSIVE_URL, "CID", None),
        );
        assert_eq!(
            transcoding_target("https://x/stream/progressive?foo=1", "CID", Some("A")),
            "https://x/stream/progressive?foo=1&client_id=CID&track_authorization=A",
        );
    }

    #[test]
    fn previews_snippets_and_encrypted_streams_are_never_ranked() {
        let all = [
            transcoding("https://a/preview/x", "mp3_1_0", "progressive", false),
            transcoding("https://a/snip", "mp3_1_0", "progressive", true),
            transcoding("https://a/enc", "aac_160k", "encrypted-hls", false),
            transcoding("https://a/ok", "aac_160k", "hls", false),
        ];
        let ranked = ranked_transcodings(&all);
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].url, "https://a/ok");
    }

    #[test]
    fn progressive_goes_first_then_hls_each_by_preset_order() {
        let all = [
            transcoding("https://a/hls-aac", "aac_160k", "hls", false),
            transcoding("https://a/hls-mp3", "mp3_1_0", "hls", false),
            transcoding("https://a/prog-opus", "opus_0_0", "progressive", false),
            transcoding("https://a/prog-mp3", "mp3_1_0", "progressive", false),
            transcoding("https://a/prog-odd", "odd", "progressive", false),
        ];
        let urls: Vec<&str> = ranked_transcodings(&all)
            .into_iter()
            .map(|item| item.url.as_str())
            .collect();
        assert_eq!(
            urls,
            [
                "https://a/prog-mp3",
                "https://a/prog-opus",
                "https://a/prog-odd",
                "https://a/hls-mp3",
                "https://a/hls-aac",
            ]
        );
    }

    #[test]
    fn the_client_id_is_read_from_the_hydration_blob() {
        let html = r#"<script>window.__sc_hydration = [{"hydratable": "apiClient", "data": {"id": "abc123", "x": 1}}]</script>"#;
        assert_eq!(client_id_from_hydration(html).as_deref(), Some("abc123"));
        assert_eq!(client_id_from_hydration("<html></html>"), None);
    }

    #[tokio::test]
    async fn three_failures_in_a_row_open_the_circuit_and_a_success_closes_it() {
        let dir = tempfile::tempdir().unwrap();
        let anon = Anon::new(sc_api::testing::net(dir.path()));
        anon.note_failure();
        anon.note_failure();
        assert!(!anon.in_cooldown());
        anon.note_failure();
        assert!(anon.in_cooldown());
        assert_eq!(
            anon.get_stream("soundcloud:tracks:1", &|_| {}).await,
            Ok(None)
        );
        anon.note_success();
        assert!(!anon.in_cooldown());
    }
}
