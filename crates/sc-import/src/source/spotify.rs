use std::sync::atomic::Ordering;
use std::time::Duration;

use sc_net::Net;

use crate::failure::{Failure, ImportFailureCode};
use crate::http;

use super::spotify_embed::{find_entity, read_entity};
use super::{Cancel, ExtList, parse_url};

const EMBED_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/138.0.0.0 Safari/537.36";
const EMBED_ATTEMPTS: u32 = 3;

#[derive(Debug, PartialEq, Eq)]
pub struct SpotifyRef {
    pub kind: &'static str,
    pub id: String,
}

fn kind_of(word: &str) -> Option<&'static str> {
    ["playlist", "album", "track"]
        .into_iter()
        .find(|kind| *kind == word)
}

fn valid_id(id: &str) -> bool {
    (10..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

pub fn parse(input: &str) -> Option<SpotifyRef> {
    let raw = input.trim();
    if let Some(rest) = raw.strip_prefix("spotify:") {
        let (kind, id) = rest.split_once(':')?;
        return Some(SpotifyRef {
            kind: kind_of(kind)?,
            id: id.to_string(),
        })
        .filter(|found| valid_id(&found.id));
    }
    let url = parse_url(raw)?;
    if !matches!(url.host_str()?, "open.spotify.com" | "play.spotify.com") {
        return None;
    }
    let mut parts = url
        .path_segments()?
        .filter(|part| !part.starts_with("intl-") && *part != "embed");
    let kind = kind_of(parts.next()?)?;
    let id = parts.next()?;
    valid_id(id).then(|| SpotifyRef {
        kind,
        id: id.to_string(),
    })
}

pub(crate) async fn fetch(
    net: &Net,
    base: &str,
    retry_pause: Duration,
    source: &SpotifyRef,
    cancel: &Cancel,
) -> Result<ExtList, Failure> {
    let mut failure = Failure::new(
        ImportFailureCode::SourceUnparsed,
        "no data in the embed page",
    );
    for attempt in 0..EMBED_ATTEMPTS {
        if cancel.load(Ordering::Relaxed) {
            return Err(Failure::unavailable("cancelled"));
        }
        if attempt > 0 && !retry_pause.is_zero() {
            tokio::time::sleep(retry_pause).await;
            if cancel.load(Ordering::Relaxed) {
                return Err(Failure::unavailable("cancelled"));
            }
        }
        match fetch_page(net, base, source, cancel).await {
            Err(error) if error.code == ImportFailureCode::SourceUnparsed => failure = error,
            result => return result,
        }
    }
    Err(failure)
}

async fn fetch_page(
    net: &Net,
    base: &str,
    source: &SpotifyRef,
    cancel: &Cancel,
) -> Result<ExtList, Failure> {
    let base = base.trim_end_matches('/');
    let url = format!("{base}/embed/{}/{}", source.kind, source.id);
    let headers = vec![
        ("User-Agent".to_string(), EMBED_USER_AGENT.to_string()),
        ("Accept-Language".to_string(), "en".to_string()),
    ];
    let resp = http::get(net, url, headers, cancel)
        .await
        .map_err(Failure::unavailable)?;
    if resp.status == 404 {
        return Err(Failure::with_status(
            ImportFailureCode::SourceNotFound,
            404,
            "HTTP 404",
        ));
    }
    if !(200..300).contains(&resp.status) {
        return Err(Failure::with_status(
            ImportFailureCode::SourceUnavailable,
            resp.status,
            format!("HTTP {}", resp.status),
        ));
    }
    let html = resp.text();
    let entity = find_entity(&html).ok_or_else(|| {
        Failure::new(
            ImportFailureCode::SourceUnparsed,
            "no data in the embed page",
        )
    })?;
    let list = read_entity(&entity, source.kind);
    if list.tracks.is_empty() {
        return Err(Failure::new(ImportFailureCode::SourceEmpty, "no tracks"));
    }
    Ok(list)
}

#[cfg(test)]
#[path = "spotify_tests.rs"]
mod tests;
