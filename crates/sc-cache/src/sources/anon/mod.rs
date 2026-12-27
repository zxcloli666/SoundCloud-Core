mod budget;
mod wire;

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::time::Duration;

use bytes::Bytes;
use sc_model::track_id;
use sc_net::Net;
use tokio::sync::{Mutex, RwLock};
use tokio::time::Instant;

use self::budget::ResolveBudget;
use self::wire::{
    Media, Resolved, ResolvedTrack, client_id_from_hydration, looks_like_resource_gone,
    ranked_transcodings, transcoding_target,
};
use super::hls::{Progress, download_hls_full, download_progressive};
use crate::fsops::now_secs;

const SC_BASE_URL: &str = "https://soundcloud.com";
const SC_API_V2: &str = "https://api-v2.soundcloud.com";
const SC_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";
const FAIL_THRESHOLD: u8 = 3;
const COOLDOWN_SECS: u64 = 300;
const CLIENT_ID_MIN_REFRESH: Duration = Duration::from_secs(30);

pub(crate) enum AnonTarget {
    Progressive(String),
    Hls(String),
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

    pub(crate) fn record_live_outcome(&self, ok: bool) {
        if ok {
            self.note_success();
        } else {
            self.note_failure();
        }
    }

    pub(crate) async fn resolve_targets(
        &self,
        track_urn: &str,
    ) -> Result<Option<Vec<AnonTarget>>, String> {
        if self.in_cooldown() {
            return Ok(None);
        }
        let Some(id) = track_id(track_urn) else {
            return Ok(None);
        };
        let mut budget = ResolveBudget::new();
        let mut media = match self.media(&mut budget, id, "get track").await {
            Ok(media) => media,
            Err(err) => {
                self.note_failure();
                return Err(err);
            }
        };
        if media.transcodings.is_empty() {
            if let Err(err) = budget.spend(self.refresh_client_id()).await {
                self.note_failure();
                return Err(err);
            }
            media = match self.media(&mut budget, id, "retry get track").await {
                Ok(media) => media,
                Err(err) => {
                    self.note_failure();
                    return Err(err);
                }
            };
            if media.transcodings.is_empty() {
                return Ok(None);
            }
        }
        let ranked = ranked_transcodings(&media.transcodings);
        if ranked.is_empty() {
            return Ok(None);
        }
        let authorization = media.authorization.as_deref();
        let mut targets = Vec::new();
        let mut last_error = None;
        let mut only_resource_gone = true;
        for transcoding in ranked {
            let resolve = self.resolve_transcoding_url(&transcoding.url, authorization);
            match budget.spend(resolve).await {
                Ok(url) => {
                    if transcoding.progressive() {
                        targets.push(AnonTarget::Progressive(url));
                    } else {
                        targets.push(AnonTarget::Hls(url));
                    }
                }
                Err(err) => {
                    only_resource_gone &= looks_like_resource_gone(&err);
                    last_error = Some(format!("resolve {} failed: {err}", transcoding.label()));
                    if budget.is_spent() {
                        break;
                    }
                }
            }
        }
        if !targets.is_empty() {
            return Ok(Some(targets));
        }
        if only_resource_gone {
            return Ok(None);
        }
        self.note_failure();
        Err(last_error.unwrap_or_else(|| "all anon transcodings failed".into()))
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

#[cfg(test)]
mod tests;
