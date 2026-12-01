use std::collections::HashSet;
use std::sync::atomic::Ordering;

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use sc_net::Net;
use serde_json::{Value, json};

use crate::failure::{Failure, ImportFailureCode};
use crate::http;

use super::youtube_page::{collect, playlist_title};
use super::youtube_ref::YtRef;
use super::youtube_title::to_track;
use super::{Cancel, ExtList, ExtTrack, OnRead};

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/138.0.0.0 Safari/537.36";
const CLIENT_VERSION: &str = "2.20260708.00.00";
const TRACK_LIMIT: usize = 2000;
const MAX_PAGES: usize = 120;

pub(crate) async fn fetch(
    net: &Net,
    base: &str,
    source: &YtRef,
    cancel: &Cancel,
    on_read: OnRead<'_>,
) -> Result<ExtList, Failure> {
    match source {
        YtRef::Video(id) => video(net, base, id, cancel).await,
        YtRef::Playlist(id) => playlist(net, base, id, cancel, on_read).await,
    }
}

async fn video(net: &Net, base: &str, id: &str, cancel: &Cancel) -> Result<ExtList, Failure> {
    let base = base.trim_end_matches('/');
    let watch = format!("https://www.youtube.com/watch?v={id}");
    let encoded = utf8_percent_encode(&watch, NON_ALPHANUMERIC).to_string();
    let url = format!("{base}/oembed?format=json&url={encoded}");
    let headers = vec![("User-Agent".to_string(), USER_AGENT.to_string())];
    let resp = http::get(net, url, headers, cancel)
        .await
        .map_err(Failure::unavailable)?;
    if matches!(resp.status, 400 | 401 | 403 | 404) {
        return Err(Failure::new(
            ImportFailureCode::SourceNotFound,
            format!("HTTP {}", resp.status),
        ));
    }
    if !(200..300).contains(&resp.status) {
        return Err(Failure::unavailable(format!("HTTP {}", resp.status)));
    }
    let info: Value = resp.json().map_err(Failure::unavailable)?;
    let title = info["title"].as_str().unwrap_or("");
    let channel = info["author_name"].as_str().unwrap_or("");
    let track = to_track(title, channel, None);
    Ok(ExtList {
        title: track.label(),
        tracks: vec![track],
        partial: false,
    })
}

async fn call(
    net: &Net,
    base: &str,
    endpoint: &str,
    body: Value,
    cancel: &Cancel,
) -> Result<Value, Failure> {
    let base = base.trim_end_matches('/');
    let mut payload = json!({
        "context": {"client": {
            "clientName": "WEB",
            "clientVersion": CLIENT_VERSION,
            "hl": "en",
            "gl": "US",
        }}
    });
    if let (Some(map), Some(extra)) = (payload.as_object_mut(), body.as_object()) {
        map.extend(extra.clone());
    }
    let url = format!("{base}/youtubei/v1/{endpoint}?prettyPrint=false");
    let headers = vec![
        ("User-Agent".to_string(), USER_AGENT.to_string()),
        ("Origin".to_string(), "https://www.youtube.com".to_string()),
        ("X-YouTube-Client-Name".to_string(), "1".to_string()),
        (
            "X-YouTube-Client-Version".to_string(),
            CLIENT_VERSION.to_string(),
        ),
    ];
    let resp = http::post_json(net, url, headers, &payload, cancel)
        .await
        .map_err(Failure::unavailable)?;
    if resp.status == 404 {
        return Err(Failure::new(ImportFailureCode::SourceNotFound, "HTTP 404"));
    }
    if !(200..300).contains(&resp.status) {
        return Err(Failure::unavailable(format!("HTTP {}", resp.status)));
    }
    resp.json().map_err(Failure::unavailable)
}

async fn playlist(
    net: &Net,
    base: &str,
    id: &str,
    cancel: &Cancel,
    on_read: OnRead<'_>,
) -> Result<ExtList, Failure> {
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    let mut tokens = Vec::new();
    let first = call(
        net,
        base,
        "browse",
        json!({"browseId": format!("VL{id}")}),
        cancel,
    )
    .await?;
    let title = playlist_title(&first);
    collect(&first, &mut entries, &mut seen, &mut tokens);
    on_read(entries.len(), 0);

    for _ in 0..MAX_PAGES {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Some(token) = tokens.pop().filter(|_| entries.len() < TRACK_LIMIT) else {
            break;
        };
        tokens.clear();
        let before = entries.len();
        let page = call(net, base, "browse", json!({"continuation": token}), cancel).await?;
        collect(&page, &mut entries, &mut seen, &mut tokens);
        on_read(entries.len(), 0);
        if entries.len() == before {
            break;
        }
    }

    if entries.is_empty() && !cancel.load(Ordering::Relaxed) {
        let next = call(net, base, "next", json!({"playlistId": id}), cancel).await?;
        collect(&next, &mut entries, &mut seen, &mut Vec::new());
    }
    if entries.is_empty() && !cancel.load(Ordering::Relaxed) {
        return Err(Failure::new(
            ImportFailureCode::SourceEmpty,
            "playlist is empty or private",
        ));
    }
    entries.truncate(TRACK_LIMIT);
    let tracks: Vec<ExtTrack> = entries
        .iter()
        .map(|entry| to_track(&entry.title, &entry.channel, entry.duration_ms))
        .collect();
    Ok(ExtList {
        title: title.unwrap_or_default(),
        tracks,
        partial: false,
    })
}
