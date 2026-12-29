use std::time::Duration;

use url::Url;

use crate::error::{Result, StreamError};
use crate::m3u8_attrs::{find_attr, parse_attrs, parse_hex_iv, resolve_url};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyMethod {
    None,
    Aes128,
    SampleAes,
    SampleAesCtr,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SegmentKey {
    None,
    Aes128 {
        uri: String,
        iv: [u8; 16],
    },
    SampleAes {
        method: KeyMethod,
        uri: Option<String>,
        iv: Option<[u8; 16]>,
    },
}

impl SegmentKey {
    pub fn method(&self) -> KeyMethod {
        match self {
            Self::None => KeyMethod::None,
            Self::Aes128 { .. } => KeyMethod::Aes128,
            Self::SampleAes { method, .. } => *method,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistSegment {
    pub url: String,
    pub sequence: u64,
    pub duration: Duration,
    pub key: SegmentKey,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playlist {
    pub init_uri: Option<String>,
    pub media_sequence: u64,
    pub segments: Vec<PlaylistSegment>,
    pub total_duration: Duration,
}

enum ActiveKey {
    None,
    Aes128 {
        uri: String,
        explicit_iv: Option<[u8; 16]>,
    },
    SampleAes {
        method: KeyMethod,
        uri: Option<String>,
        explicit_iv: Option<[u8; 16]>,
    },
}

pub fn parse_m3u8(body: &str, base_url: &str) -> Result<Playlist> {
    let base = Url::parse(base_url)
        .map_err(|err| StreamError::Playlist(format!("invalid base url: {err}")))?;

    let mut init_uri = None;
    let mut media_sequence = 0u64;
    let mut active_key = ActiveKey::None;
    let mut pending_duration = Duration::ZERO;
    let mut segments = Vec::new();
    let mut total_duration = Duration::ZERO;

    for raw_line in body.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            media_sequence = rest
                .trim()
                .parse::<u64>()
                .map_err(|_| StreamError::Playlist("invalid media sequence".into()))?;
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
            let attrs = parse_attrs(rest);
            let uri = find_attr(&attrs, "URI")
                .ok_or_else(|| StreamError::Playlist("EXT-X-MAP missing URI".into()))?;
            init_uri = Some(resolve_url(&base, uri)?);
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-KEY:") {
            active_key = parse_key(&base, rest)?;
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let secs_str = rest.split(',').next().unwrap_or("").trim();
            let secs = secs_str
                .parse::<f64>()
                .map_err(|_| StreamError::Playlist("invalid EXTINF duration".into()))?;
            pending_duration = Duration::try_from_secs_f64(secs)
                .map_err(|_| StreamError::Playlist("invalid EXTINF duration".into()))?;
            continue;
        }
        if line.starts_with('#') {
            continue;
        }

        let seq = media_sequence
            .checked_add(segments.len() as u64)
            .ok_or_else(|| StreamError::Playlist("media sequence overflow".into()))?;
        let url = resolve_url(&base, line)?;
        let key = match &active_key {
            ActiveKey::None => SegmentKey::None,
            ActiveKey::Aes128 { uri, explicit_iv } => SegmentKey::Aes128 {
                uri: uri.clone(),
                iv: explicit_iv.unwrap_or_else(|| u128::from(seq).to_be_bytes()),
            },
            ActiveKey::SampleAes {
                method,
                uri,
                explicit_iv,
            } => SegmentKey::SampleAes {
                method: *method,
                uri: uri.clone(),
                iv: *explicit_iv,
            },
        };
        total_duration = total_duration.saturating_add(pending_duration);
        segments.push(PlaylistSegment {
            url,
            sequence: seq,
            duration: pending_duration,
            key,
        });
        pending_duration = Duration::ZERO;
    }

    if segments.is_empty() {
        return Err(StreamError::Playlist("playlist has no segments".into()));
    }
    Ok(Playlist {
        init_uri,
        media_sequence,
        segments,
        total_duration,
    })
}

fn parse_key(base: &Url, attrs_raw: &str) -> Result<ActiveKey> {
    let attrs = parse_attrs(attrs_raw);
    let method = find_attr(&attrs, "METHOD").unwrap_or("NONE");
    match method {
        "NONE" => Ok(ActiveKey::None),
        "AES-128" => {
            let uri_raw = find_attr(&attrs, "URI")
                .ok_or_else(|| StreamError::Playlist("AES-128 key missing URI".into()))?;
            let uri = resolve_url(base, uri_raw)?;
            let explicit_iv = find_attr(&attrs, "IV").map(parse_hex_iv).transpose()?;
            Ok(ActiveKey::Aes128 { uri, explicit_iv })
        }
        "SAMPLE-AES" | "SAMPLE-AES-CTR" => {
            let kind = if method == "SAMPLE-AES-CTR" {
                KeyMethod::SampleAesCtr
            } else {
                KeyMethod::SampleAes
            };
            let uri = find_attr(&attrs, "URI")
                .map(|raw| resolve_url(base, raw))
                .transpose()?;
            let explicit_iv = find_attr(&attrs, "IV").map(parse_hex_iv).transpose()?;
            Ok(ActiveKey::SampleAes {
                method: kind,
                uri,
                explicit_iv,
            })
        }
        other => Err(StreamError::Playlist(format!(
            "unsupported EXT-X-KEY method: {other}"
        ))),
    }
}
