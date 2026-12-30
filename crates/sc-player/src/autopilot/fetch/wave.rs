use std::collections::{HashMap, HashSet};
use std::time::Duration;

use sc_api::{Api, ApiError, Call};
use sc_model::{Track, canonical_track_urn};
use serde::Deserialize;
use serde_json::Value;

use super::{by_urns, segment};
use crate::prefs::Prefs;
use crate::recommend::{WaveAsk, WaveBatch, WaveSeed};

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

pub(crate) async fn wave(api: &Api, ask: &WaveAsk, prefs: &Prefs) -> Result<WaveBatch, ApiError> {
    let path = match &ask.seed {
        WaveSeed::User => "/recommendations/wave".to_owned(),
        WaveSeed::Track(urn) => {
            let Some(seed) = canonical_track_urn(urn) else {
                return Ok(WaveBatch::default());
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
    let hide_liked = if prefs.soundwave_hide_liked { "1" } else { "0" };
    call = call
        .query("hide_listened", hide_listened)
        .query("hide_liked", hide_liked);
    if prefs.soundwave_no_remixes {
        call = call.query("no_remixes", "true");
    }
    let mut retries = 0;
    let wave: Wave = loop {
        match api.call(call.clone()).await {
            Ok(wave) => break wave,
            Err(error)
                if retries < 2
                    && crate::telemetry::is_retryable(&error)
                    && error.retry_after().unwrap_or_default() <= 3 =>
            {
                let delay = sc_api::pacing::retry_delay(retries, &error, fastrand::f64())
                    .max(Duration::from_secs(error.retry_after().unwrap_or_default()))
                    + Duration::from_millis(fastrand::u64(0..250));
                retries += 1;
                tokio::time::sleep(delay).await;
            }
            Err(error) => {
                tracing::debug!(
                    status = error.status(),
                    retries,
                    "[Player] wave unavailable"
                );
                return Err(error);
            }
        }
    };
    Ok(WaveBatch {
        tracks: resolve(api, wave.tracks).await,
        cursor: wave.cursor.unwrap_or_default(),
    })
}

async fn resolve(api: &Api, results: Vec<Recommended>) -> Vec<Track> {
    let mut tracks = HashMap::new();
    let mut order = Vec::new();
    let mut seen = HashSet::new();
    for result in results {
        let outer = result
            .urn
            .as_deref()
            .and_then(canonical_track_urn)
            .or_else(|| urn_of(&result.id));
        if let Some(raw) = result.track
            && let Ok(mut track) = serde_json::from_value::<Track>(raw)
            && let Some(id) = canonical_track_urn(&track.urn)
        {
            if outer.as_ref().is_some_and(|expected| *expected != id) {
                continue;
            }
            track.urn = id.clone();
            tracks.insert(id.clone(), track);
            if seen.insert(id.clone()) {
                order.push(id);
            }
            continue;
        }
        if let Some(id) = outer
            && seen.insert(id.clone())
        {
            order.push(id);
        }
    }
    let missing = order
        .iter()
        .filter(|id| !tracks.contains_key(*id))
        .cloned()
        .collect();
    for track in by_urns(api, missing).await {
        tracks.insert(track.urn.clone(), track);
    }
    order
        .into_iter()
        .filter_map(|id| tracks.remove(&id))
        .collect()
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
