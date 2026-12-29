use sc_stream::{KeyMethod, SegmentKey, parse_m3u8};
use serde::Serialize;

use crate::error::MobileError;

#[derive(Serialize)]
struct ManifestJson {
    init_uri: Option<String>,
    media_sequence: u64,
    total_duration_ms: u64,
    segments: Vec<SegmentJson>,
}

#[derive(Serialize)]
struct SegmentJson {
    url: String,
    sequence: u64,
    duration_ms: u64,
    key_method: &'static str,
    key_uri: Option<String>,
    key_iv_hex: Option<String>,
}

#[uniffi::export]
pub fn parse_hls_manifest_json(body: String, base_url: String) -> Result<String, MobileError> {
    let parsed = parse_m3u8(&body, &base_url).map_err(|err| MobileError::Stream {
        reason: err.to_string(),
    })?;
    let segments = parsed
        .segments
        .into_iter()
        .map(|seg| {
            let (key_method, key_uri, key_iv_hex) = match seg.key {
                SegmentKey::None => ("none", None, None),
                SegmentKey::Aes128 { uri, iv } => ("aes-128", Some(uri), Some(bytes_to_hex(&iv))),
                SegmentKey::SampleAes { method, uri, iv } => {
                    let kind = match method {
                        KeyMethod::SampleAesCtr => "sample-aes-ctr",
                        _ => "sample-aes",
                    };
                    (kind, uri, iv.map(|b| bytes_to_hex(&b)))
                }
            };
            SegmentJson {
                url: seg.url,
                sequence: seg.sequence,
                duration_ms: u64::try_from(seg.duration.as_millis()).unwrap_or(u64::MAX),
                key_method,
                key_uri,
                key_iv_hex,
            }
        })
        .collect();
    let payload = ManifestJson {
        init_uri: parsed.init_uri,
        media_sequence: parsed.media_sequence,
        total_duration_ms: u64::try_from(parsed.total_duration.as_millis()).unwrap_or(u64::MAX),
        segments,
    };
    serde_json::to_string(&payload).map_err(|err| MobileError::Internal {
        reason: err.to_string(),
    })
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(out, "{byte:02x}");
    }
    out
}
