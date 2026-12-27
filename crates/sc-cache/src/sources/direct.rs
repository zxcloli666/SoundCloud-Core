use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use base64::Engine as _;
use bytes::Bytes;
use futures_util::future::{BoxFuture, FutureExt, select_all};
use sc_net::Net;
use serde::Deserialize;

use super::failure::{Miss, http_failure, refused_by_both, refused_for};
use super::hls::{Progress, download_hls_full, download_progressive};
use crate::meta::PlaybackQuality;
use crate::ports::Decryptor;
use crate::write::DownloadError;

#[derive(Deserialize)]
struct DownloadResponse {
    candidates: Vec<Candidate>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub(crate) enum Candidate {
    Progressive {
        #[serde(default = "default_sq")]
        quality: String,
        #[serde(default)]
        preset: String,
        url: String,
    },
    Hls {
        #[serde(default = "default_sq")]
        quality: String,
        #[serde(default)]
        preset: String,
        manifest_url: String,
    },
    EncryptedHls {
        #[serde(default = "default_sq")]
        quality: String,
        #[serde(default)]
        preset: String,
        init_base64: String,
        segments: Vec<String>,
        key_base64: String,
    },
}

fn default_sq() -> String {
    "sq".to_string()
}

impl Candidate {
    fn quality(&self) -> &str {
        match self {
            Self::Progressive { quality, .. }
            | Self::Hls { quality, .. }
            | Self::EncryptedHls { quality, .. } => quality,
        }
    }

    fn preset(&self) -> &str {
        match self {
            Self::Progressive { preset, .. }
            | Self::Hls { preset, .. }
            | Self::EncryptedHls { preset, .. } => preset,
        }
    }

    fn kind_label(&self) -> &'static str {
        match self {
            Self::Progressive { .. } => "progressive",
            Self::Hls { .. } => "hls",
            Self::EncryptedHls { .. } => "encrypted-hls",
        }
    }

    pub(crate) fn kind_score(&self) -> u32 {
        match self {
            Self::Progressive { .. } => 0,
            Self::Hls { .. } => 1,
            Self::EncryptedHls { .. } => 2,
        }
    }

    pub(crate) fn playback_quality(&self) -> PlaybackQuality {
        PlaybackQuality::from_label(Some(self.quality()))
    }
}

pub(crate) struct DirectResult {
    pub data: Bytes,
    pub quality: PlaybackQuality,
}

pub(crate) async fn fetch_candidates(
    net: &Net,
    download_urls: &[String],
    session_id: Option<&str>,
) -> Result<Vec<Candidate>, Miss> {
    let mut pending: Vec<BoxFuture<'_, Result<Vec<Candidate>, String>>> = download_urls
        .iter()
        .map(|endpoint| fetch_usable(net, endpoint, session_id).boxed())
        .collect();
    let mut last_err = String::from("no /download URLs");
    let mut refused = Some(Duration::ZERO);
    while !pending.is_empty() {
        let (result, _, remaining) = select_all(pending).await;
        match result {
            Ok(candidates) => return Ok(candidates),
            Err(err) => {
                refused = refused_by_both(refused, refused_for(&err));
                last_err = err;
            }
        }
        pending = remaining;
    }
    Err(Miss {
        err: last_err,
        refused,
    })
}

async fn fetch_usable(
    net: &Net,
    endpoint: &str,
    session_id: Option<&str>,
) -> Result<Vec<Candidate>, String> {
    let response = fetch_download(net, endpoint, session_id)
        .await
        .inspect_err(|error| tracing::warn!("[direct] {endpoint} failed: {error}"))?;
    let usable: Vec<Candidate> = response
        .candidates
        .into_iter()
        .filter(|candidate| candidate.quality() != "lq")
        .collect();
    if usable.is_empty() {
        tracing::info!("[direct] {endpoint} returned no usable candidates");
        return Err("no usable candidates".into());
    }
    let listing = usable
        .iter()
        .map(|candidate| {
            format!(
                "{}/{}/{}",
                candidate.kind_label(),
                candidate.quality(),
                candidate.preset()
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    tracing::info!("[direct] {endpoint} candidates: [{listing}]");
    Ok(usable)
}

pub(crate) async fn consume_at(
    net: &Net,
    decryptor: Option<&dyn Decryptor>,
    candidates: &[Candidate],
    tier: PlaybackQuality,
    receiving: &AtomicBool,
    progress: Progress<'_>,
) -> Option<DirectResult> {
    let picked: Vec<&Candidate> = pick_for(candidates, tier)
        .into_iter()
        .filter(|candidate| decryptor.is_some() || candidate.kind_score() < 2)
        .collect();
    if picked.is_empty() {
        return None;
    }
    receiving.store(true, Ordering::Relaxed);
    for candidate in picked {
        match consume(net, decryptor, candidate, progress).await {
            Ok(data) => {
                tracing::info!(
                    "[direct] hit {} ({} {})",
                    candidate.kind_label(),
                    candidate.quality(),
                    candidate.preset()
                );
                return Some(DirectResult {
                    data,
                    quality: candidate.playback_quality(),
                });
            }
            Err(error) => tracing::warn!(
                "[direct] {} {} {} failed: {error}",
                candidate.kind_label(),
                candidate.quality(),
                candidate.preset()
            ),
        }
    }
    None
}

async fn fetch_download(
    net: &Net,
    endpoint: &str,
    session_id: Option<&str>,
) -> Result<DownloadResponse, String> {
    let (response, hop) = net
        .audio_get_in_order(endpoint, session_id)
        .await
        .map_err(|error| format!("request: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        let (DownloadError::Fatal(error) | DownloadError::Retryable(error)) =
            http_failure(status, response).await;
        return Err(error);
    }
    tracing::info!("[direct] endpoint via {:?}", hop.tier);
    response
        .json::<DownloadResponse>()
        .await
        .map_err(|error| format!("decode: {error}"))
}

pub(crate) fn pick_for(candidates: &[Candidate], tier: PlaybackQuality) -> Vec<&Candidate> {
    let mut picked: Vec<&Candidate> = candidates
        .iter()
        .filter(|candidate| candidate.playback_quality().rank() >= tier.rank())
        .collect();
    picked.sort_by_key(|candidate| {
        let rank = candidate.playback_quality().rank();
        let order = if tier.rank() > PlaybackQuality::Sq.rank() {
            u8::MAX - rank
        } else {
            rank
        };
        (order, candidate.kind_score())
    });
    picked
}

async fn consume(
    net: &Net,
    decryptor: Option<&dyn Decryptor>,
    candidate: &Candidate,
    progress: Progress<'_>,
) -> Result<Bytes, String> {
    let client = net.media_client();
    match candidate {
        Candidate::Progressive { url, .. } => download_progressive(client, url, progress).await,
        Candidate::Hls { manifest_url, .. } => {
            download_hls_full(client, manifest_url, progress).await
        }
        Candidate::EncryptedHls {
            init_base64,
            segments,
            key_base64,
            ..
        } => {
            let decryptor = decryptor.ok_or("no decryptor")?;
            consume_encrypted(net, decryptor, init_base64, segments, key_base64, progress).await
        }
    }
}

async fn consume_encrypted(
    net: &Net,
    decryptor: &dyn Decryptor,
    init_b64: &str,
    segments: &[String],
    key_b64: &str,
    progress: Progress<'_>,
) -> Result<Bytes, String> {
    let b64 = base64::engine::general_purpose::STANDARD;
    let init = b64
        .decode(init_b64)
        .map_err(|error| format!("init: {error}"))?;
    let key_bytes = b64
        .decode(key_b64)
        .map_err(|error| format!("key: {error}"))?;
    let key: [u8; 16] = key_bytes
        .try_into()
        .map_err(|bytes: Vec<u8>| format!("key length {}", bytes.len()))?;
    let mut buf = init;
    for (fetched, url) in segments.iter().enumerate() {
        let response = net
            .media_client()
            .get(url)
            .send()
            .await
            .map_err(|error| format!("seg request: {error}"))?;
        if !response.status().is_success() {
            return Err(format!("seg HTTP {}", response.status()));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|error| format!("seg body: {error}"))?;
        buf.extend_from_slice(&decryptor.decrypt_segment(&bytes, &key)?);
        progress((fetched + 1) as f64 / segments.len() as f64);
    }
    Ok(Bytes::from(buf))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Reply, Server};

    fn candidate(quality: &str, preset: &str) -> Candidate {
        Candidate::Hls {
            quality: quality.into(),
            preset: preset.into(),
            manifest_url: format!("https://cf-hls-media.sndcdn.com/{preset}.m3u8"),
        }
    }

    fn presets(picked: Vec<&Candidate>) -> Vec<&str> {
        picked.into_iter().map(Candidate::preset).collect()
    }

    async fn download_answering(status: u16) -> (Server, String) {
        let server =
            Server::start(move |_| Reply::status(status).header("retry-after", "30")).await;
        let url = server.url("/download");
        (server, url)
    }

    #[tokio::test]
    async fn a_busy_download_refuses_the_tier_only_when_every_endpoint_is_busy() {
        let dir = tempfile::tempdir().unwrap();
        let net = sc_api::testing::net(dir.path());
        let (_a, busy_a) = download_answering(429).await;
        let (_b, busy_b) = download_answering(429).await;
        let refused = fetch_candidates(&net, &[busy_a, busy_b], None).await.err();
        assert_eq!(
            refused.and_then(|miss| miss.refused),
            Some(Duration::from_secs(30))
        );

        let (_c, busy) = download_answering(429).await;
        let (_d, broken) = download_answering(502).await;
        let failed = fetch_candidates(&net, &[busy, broken], None).await.err();
        assert!(failed.is_some_and(|miss| miss.refused.is_none()));
    }

    #[test]
    fn a_tier_takes_only_itself_and_better_best_first() {
        let all = [
            candidate("sq", "mp3_1_0"),
            candidate("hq", "aac_160k"),
            candidate("uq", "aac_256k"),
        ];
        assert_eq!(presets(pick_for(&all, PlaybackQuality::Uq)), ["aac_256k"]);
        assert_eq!(
            presets(pick_for(&all, PlaybackQuality::Hq)),
            ["aac_256k", "aac_160k"]
        );
        assert_eq!(
            presets(pick_for(&all, PlaybackQuality::Sq)),
            ["mp3_1_0", "aac_160k", "aac_256k"]
        );
    }

    #[tokio::test]
    async fn without_a_decryptor_encrypted_candidates_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let net = sc_api::testing::net(dir.path());
        let only = [Candidate::EncryptedHls {
            quality: "hq".into(),
            preset: "aac_160k".into(),
            init_base64: String::new(),
            segments: Vec::new(),
            key_base64: String::new(),
        }];
        let receiving = AtomicBool::new(false);
        let found = consume_at(&net, None, &only, PlaybackQuality::Hq, &receiving, &|_| {}).await;
        assert!(found.is_none());
        assert!(!receiving.load(Ordering::Relaxed));
    }
}
