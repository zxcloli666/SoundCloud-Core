use percent_encoding::percent_decode_str;
use sc_api::{ApiError, Call};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::keys::segment;
use crate::library::{Library, lock};

const LINK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const NON_ENTITY_PATHS: [&str; 10] = [
    "discover",
    "search",
    "you",
    "stream",
    "upload",
    "charts",
    "pages",
    "settings",
    "notifications",
    "messages",
];
const TRAILING: &[char] = &[')', '.', ',', '!', '?', '»', ';', ':', ']', '}', '…', '*'];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SoundCloudLink {
    Urn { urn: String },
    Url { url: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum LinkFailure {
    NotFound,
    Unsupported,
    Unreachable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum LinkOutcome {
    Resolved { urn: String, route: String },
    Failed { failure: LinkFailure },
}

#[derive(Deserialize)]
struct Resolved {
    urn: String,
}

pub fn find_soundcloud_link(text: &str) -> Option<SoundCloudLink> {
    let trimmed = text.trim();
    if let Some(urn) = parse_bare_urn(trimmed) {
        return Some(SoundCloudLink::Urn { urn });
    }
    let bytes = trimmed.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        let Some(pos) = find_host_marker(&trimmed[at..]) else {
            break;
        };
        let marker = at + pos;
        let start = scan_url_start(trimmed, marker);
        let end = scan_url_end(trimmed, marker);
        at = end.max(marker + 1);
        if start > 0 {
            let prev = trimmed[..start].chars().next_back().unwrap_or(' ');
            if prev.is_ascii_alphanumeric() || matches!(prev, '_' | '.' | '@' | '-') {
                continue;
            }
        }
        let raw = trimmed[start..end]
            .split("](")
            .next()
            .unwrap_or_default()
            .trim_end_matches(TRAILING);
        if let Some(link) = parse_url_candidate(raw) {
            return Some(link);
        }
    }
    None
}

pub fn link_route(urn: &str) -> Option<String> {
    if let Some(digits) = urn.strip_prefix("scd:users:scd_") {
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        return Some(format!("/user/{}", segment(urn)));
    }
    let rest = urn.strip_prefix("soundcloud:")?;
    let (kind, id) = rest.split_once(':')?;
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let route_kind = match kind {
        "tracks" => "track",
        "playlists" => "playlist",
        "users" => "user",
        _ => return None,
    };
    Some(format!("/{route_kind}/{}", segment(urn)))
}

pub fn failure_from_error(error: &ApiError) -> LinkFailure {
    match error {
        ApiError::Status { status, .. } if *status >= 500 || *status == 429 => {
            LinkFailure::Unreachable
        }
        ApiError::Status { status: 400, .. } => LinkFailure::Unsupported,
        ApiError::Status { .. } => LinkFailure::NotFound,
        ApiError::Net { .. } | ApiError::Decode(_) => LinkFailure::Unreachable,
    }
}

impl Library {
    pub async fn resolve_link(&self, url: &str) -> LinkOutcome {
        if let Some(urn) = lock(&self.0.resolved).get(url) {
            return outcome_for_urn(urn);
        }
        let call = Call::get("/resolve")
            .query("url", url)
            .quiet()
            .timeout(LINK_TIMEOUT);
        match self.0.api.call::<Resolved>(call).await {
            Ok(resolved) => {
                lock(&self.0.resolved).insert(url.to_string(), resolved.urn.clone());
                outcome_for_urn(resolved.urn)
            }
            Err(error) => {
                tracing::debug!("[Library] link did not resolve: {error}");
                LinkOutcome::Failed {
                    failure: failure_from_error(&error),
                }
            }
        }
    }
}

fn outcome_for_urn(urn: String) -> LinkOutcome {
    match link_route(&urn) {
        Some(route) => LinkOutcome::Resolved { urn, route },
        None => LinkOutcome::Failed {
            failure: LinkFailure::Unsupported,
        },
    }
}

fn parse_bare_urn(raw: &str) -> Option<String> {
    let lower = raw.to_ascii_lowercase();
    if let Some(digits) = lower.strip_prefix("scd:users:scd_") {
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        return Some(format!("scd:users:scd_{digits}"));
    }
    let rest = lower.strip_prefix("soundcloud:")?;
    let (kind, id) = rest.split_once(':')?;
    urn_of(kind, id)
}

fn urn_of(kind: &str, id: &str) -> Option<String> {
    if !matches!(kind, "tracks" | "playlists" | "users") {
        return None;
    }
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(format!("soundcloud:{kind}:{id}"))
}

fn find_host_marker(slice: &str) -> Option<usize> {
    let lower = slice.to_ascii_lowercase();
    lower.find("soundcloud.com/")
}

fn scan_url_start(text: &str, marker: usize) -> usize {
    let before = &text[..marker];
    let mut start = marker;
    for (idx, ch) in before.char_indices().rev() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | ':' | '/') {
            start = idx;
        } else {
            break;
        }
    }
    let slice = &text[start..marker];
    if let Some(scheme_pos) = slice.to_ascii_lowercase().rfind("https://") {
        return start + scheme_pos;
    }
    if let Some(scheme_pos) = slice.to_ascii_lowercase().rfind("http://") {
        return start + scheme_pos;
    }
    let mut sub_start = marker;
    for (idx, ch) in before.char_indices().rev() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.') {
            sub_start = idx;
        } else {
            break;
        }
    }
    sub_start
}

fn scan_url_end(text: &str, marker: usize) -> usize {
    for (offset, ch) in text[marker..].char_indices() {
        if ch.is_whitespace() || matches!(ch, '<' | '>' | '"' | '\'') {
            return marker + offset;
        }
    }
    text.len()
}

fn parse_url_candidate(raw: &str) -> Option<SoundCloudLink> {
    let no_scheme = if let Some(rest) = strip_prefix_ci(raw, "https://") {
        rest
    } else if let Some(rest) = strip_prefix_ci(raw, "http://") {
        rest
    } else if raw.contains("://") {
        return None;
    } else {
        raw
    };
    let slash = no_scheme.find('/')?;
    let host = no_scheme[..slash].to_ascii_lowercase();
    if !is_soundcloud_host(&host) {
        return None;
    }
    let after_host = &no_scheme[slash..];
    let before_hash = after_host.split('#').next().unwrap_or(after_host);
    let (path, query) = before_hash.split_once('?').unwrap_or((before_hash, ""));
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

    if host == "w.soundcloud.com" {
        let inner = query_param(query, "url")?;
        return find_soundcloud_link(&inner);
    }
    if host == "api.soundcloud.com" || host == "api-v2.soundcloud.com" {
        let kind = segments.first()?.to_ascii_lowercase();
        let id = *segments.get(1)?;
        return urn_of(&kind, id).map(|urn| SoundCloudLink::Urn { urn });
    }
    let first = segments.first()?.to_ascii_lowercase();
    if NON_ENTITY_PATHS.contains(&first.as_str()) {
        return None;
    }
    let mut url = format!("https://{host}{path}");
    if let Some(secret) = raw_query_param(query, "secret_token") {
        url.push_str("?secret_token=");
        url.push_str(secret);
    }
    Some(SoundCloudLink::Url { url })
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn is_soundcloud_host(host: &str) -> bool {
    if host == "soundcloud.com" {
        return true;
    }
    let Some(sub) = host.strip_suffix(".soundcloud.com") else {
        return false;
    };
    !sub.is_empty()
        && sub.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn raw_query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v)
        .filter(|v| !v.is_empty())
}

fn query_param(query: &str, key: &str) -> Option<String> {
    let raw = raw_query_param(query, key)?;
    let decoded = percent_decode_str(raw).decode_utf8_lossy().into_owned();
    (!decoded.is_empty()).then_some(decoded)
}

#[cfg(test)]
#[path = "link_tests.rs"]
mod tests;
