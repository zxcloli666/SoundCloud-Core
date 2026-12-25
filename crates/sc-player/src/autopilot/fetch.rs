use std::collections::{HashMap, HashSet};

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use sc_api::{Api, ApiError, Call};
use sc_model::{Track, canonical_track_urn};
use serde::Deserialize;
use serde_json::Value;

use crate::prefs::Prefs;
use crate::recommend::{WaveAsk, WaveBatch, WaveSeed};

pub(crate) const LIKES_PATH: &str = "/me/likes/tracks";
const SUPERLIKES_PATH: &str = "/superlikes";
const ALL_PAGE: usize = 200;
const IDS_MAX: usize = 100;
const NOT_THERE: [u16; 3] = [403, 404, 502];

const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

#[derive(Deserialize, Default)]
#[serde(default)]
struct Page {
    collection: Vec<Value>,
    has_more: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Superlikes {
    collection: Vec<Value>,
    next_href: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Wave {
    tracks: Vec<Recommended>,
    cursor: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Recommended {
    id: Value,
    urn: Option<String>,
    track: Option<Value>,
}

pub(crate) fn playlist_path(urn: &str) -> String {
    format!("/playlists/{}/tracks", segment(urn))
}

pub(crate) fn superlikes_link(offset: usize, size: usize) -> String {
    format!("?limit={size}&offset={offset}")
}

pub(crate) async fn page(
    api: &Api,
    path: &str,
    size: usize,
    page: usize,
) -> Result<(Vec<Track>, bool), ApiError> {
    let call = Call::get(path).query("limit", size).query("page", page);
    let page: Page = api.call(call).await?;
    Ok((tracks(page.collection), page.has_more))
}

pub(crate) async fn all_pages(api: &Api, path: &str) -> Result<Vec<Track>, ApiError> {
    let mut all = Vec::new();
    for at in 0.. {
        let (batch, more) = page(api, path, ALL_PAGE, at).await?;
        all.extend(batch);
        if !more {
            break;
        }
    }
    Ok(all)
}

pub(crate) async fn superlikes(
    api: &Api,
    link: &str,
) -> Result<(Vec<Track>, Option<String>), ApiError> {
    let page: Superlikes = api
        .call(Call::get(format!("{SUPERLIKES_PATH}{link}")))
        .await?;
    let next = page.next_href.filter(|next| !next.is_empty());
    Ok((tracks(page.collection), next))
}

pub(crate) async fn all_superlikes(api: &Api, size: usize) -> Result<Vec<Track>, ApiError> {
    let mut all = Vec::new();
    let mut seen = HashSet::new();
    let mut link = Some(superlikes_link(0, size));
    while let Some(current) = link {
        let (batch, next) = superlikes(api, &current).await?;
        all.extend(
            batch
                .into_iter()
                .filter(|track| seen.insert(track.urn.clone())),
        );
        link = next;
    }
    Ok(all)
}

pub(crate) async fn wave(api: &Api, ask: &WaveAsk, prefs: &Prefs) -> WaveBatch {
    let path = match &ask.seed {
        WaveSeed::User => "/recommendations/wave".to_owned(),
        WaveSeed::Track(urn) => {
            let Some(seed) = canonical_track_urn(urn) else {
                return WaveBatch::default();
            };
            format!("/recommendations/wave/from-track/{}", segment(&seed))
        }
        WaveSeed::Artist(id) => format!("/recommendations/wave/from-artist/{}", segment(id)),
    };
    let mut call = Call::get(path).query("limit", ask.limit);
    if ask.moments {
        call = call.query("mode", "moments");
    }
    if let Some(cursor) = ask.cursor.as_deref().filter(|cursor| !cursor.is_empty()) {
        call = call.query("cursor", cursor);
    }
    if let Some(languages) = joined(&prefs.soundwave_languages) {
        call = call.query("languages", languages);
    }
    if let Some(genres) = joined(&prefs.soundwave_genres) {
        call = call.query("genres", genres);
    }
    let hide_listened = if prefs.soundwave_hide_listened {
        "1"
    } else {
        "0"
    };
    let hide_liked = if prefs.soundwave_hide_liked {
        "1"
    } else {
        "0"
    };
    call = call
        .query("hide_listened", hide_listened)
        .query("hide_liked", hide_liked);
    let wave: Wave = match api.call(call).await {
        Ok(wave) => wave,
        Err(error) => {
            tracing::debug!(%error, "[Player] wave failed");
            return WaveBatch::default();
        }
    };
    WaveBatch {
        tracks: resolve(api, wave.tracks).await,
        cursor: wave.cursor.unwrap_or_default(),
    }
}

pub(crate) async fn related(api: &Api, urn: &str, limit: usize) -> Result<Vec<Track>, ApiError> {
    let call = Call::get(format!("/tracks/{}/related", segment(urn)))
        .query("limit", limit)
        .query("page", 0)
        .silent(&NOT_THERE);
    match api.call::<Page>(call).await {
        Ok(page) => Ok(tracks(page.collection)),
        Err(error)
            if error
                .status()
                .is_some_and(|status| NOT_THERE.contains(&status)) =>
        {
            Ok(Vec::new())
        }
        Err(error) => Err(error),
    }
}

async fn resolve(api: &Api, results: Vec<Recommended>) -> Vec<Track> {
    let legacy: Vec<String> = results
        .iter()
        .filter(|result| result.urn.is_none())
        .filter_map(|result| urn_of(&result.id))
        .collect();
    let mut fetched: HashMap<String, Track> = by_urns(api, legacy)
        .await
        .into_iter()
        .map(|track| (track.urn.clone(), track))
        .collect();
    results
        .into_iter()
        .filter_map(|result| {
            if let Some(track) = result
                .track
                .and_then(|raw| serde_json::from_value(raw).ok())
            {
                return Some(track);
            }
            let urn = result.urn.or_else(|| urn_of(&result.id))?;
            fetched.remove(&urn)
        })
        .collect()
}

pub(crate) async fn by_urns(api: &Api, urns: Vec<String>) -> Vec<Track> {
    let mut seen = HashSet::new();
    let wanted: Vec<String> = urns
        .into_iter()
        .filter(|urn| seen.insert(urn.clone()))
        .take(IDS_MAX)
        .collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let call = Call::get("/tracks")
        .query("limit", wanted.len())
        .query("page", 0)
        .query("ids", wanted.join(","));
    match api.call::<Page>(call).await {
        Ok(page) => tracks(page.collection),
        Err(error) => {
            tracing::debug!(%error, "[Player] tracks by ids failed");
            Vec::new()
        }
    }
}

fn urn_of(id: &Value) -> Option<String> {
    match id {
        Value::String(raw) => canonical_track_urn(raw),
        Value::Number(number) => canonical_track_urn(&number.to_string()),
        _ => None,
    }
}

fn joined(list: &[String]) -> Option<String> {
    if list.is_empty() {
        return None;
    }
    let mut sorted = list.to_vec();
    sorted.sort();
    Some(sorted.join(","))
}

pub(crate) fn segment(raw: &str) -> String {
    utf8_percent_encode(raw, COMPONENT).to_string()
}

fn tracks(values: Vec<Value>) -> Vec<Track> {
    values
        .into_iter()
        .filter_map(|value| serde_json::from_value(value).ok())
        .collect()
}
