use std::sync::atomic::Ordering;
use std::time::Duration;

use futures_util::{StreamExt, stream};
use sc_api::{Api, ApiError, Call};
use sc_model::canonical_track_urn;
use serde::{Deserialize, Serialize};

use crate::config::Timing;
use crate::failure::{Failure, ImportFailureCode};
use crate::source::{Cancel, ExtList, ExtTrack};
use crate::types::{ImportProgress, ImportRow, ImportRowChunk};

pub const CHUNK_SIZE: usize = 100;
const IN_FLIGHT: usize = 2;
const RETRIES: u32 = 5;
const MAX_FAILED_CHUNKS_IN_ROW: usize = 3;
const MATCH_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Serialize)]
struct MatchItem<'a> {
    artist: &'a str,
    title: &'a str,
    duration_ms: Option<u64>,
}

#[derive(Serialize)]
struct MatchBody<'a> {
    items: Vec<MatchItem<'a>>,
}

#[derive(Deserialize)]
struct MatchReply {
    results: Vec<MatchSlot>,
}

#[derive(Deserialize)]
struct MatchSlot {
    urn: Option<String>,
}

pub(crate) async fn match_list(
    api: &Api,
    timing: &Timing,
    list: &ExtList,
    cancel: &Cancel,
    progress: &mut ImportProgress,
    on_chunk: &(dyn Fn(ImportRowChunk, &ImportProgress) + Send + Sync),
) -> Result<(), Failure> {
    let tracks = list.tracks.as_slice();
    let mut replies = stream::iter(0..tracks.len().div_ceil(CHUNK_SIZE))
        .map(|index| async move {
            let start = index * CHUNK_SIZE;
            let chunk = &tracks[start..tracks.len().min(start + CHUNK_SIZE)];
            let result = match_chunk(api, timing, chunk, cancel).await;
            (index, chunk, result)
        })
        .buffered(IN_FLIGHT);

    let mut failed_in_row = 0;
    while let Some((index, chunk, result)) = replies.next().await {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        progress.current += chunk.len();
        let done = match result {
            Ok(urns) => {
                failed_in_row = 0;
                record(progress, index, chunk, urns)
            }
            Err(error) if error.status() == Some(401) => {
                return Err(Failure::new(
                    ImportFailureCode::SessionExpired,
                    "match rejected the session (HTTP 401)",
                ));
            }
            Err(error) => {
                failed_in_row += 1;
                progress.errors += chunk.len();
                if failed_in_row >= MAX_FAILED_CHUNKS_IN_ROW {
                    return Err(Failure::new(
                        ImportFailureCode::SearchUnavailable,
                        error.to_string(),
                    ));
                }
                rows_of(index, chunk, vec![None; chunk.len()])
            }
        };
        on_chunk(done, progress);
    }
    Ok(())
}

pub(crate) async fn match_quiet(
    api: &Api,
    timing: &Timing,
    tracks: &[&ExtTrack],
    cancel: &Cancel,
) -> Result<Vec<Option<String>>, Failure> {
    let owned: Vec<ExtTrack> = tracks.iter().map(|track| (*track).clone()).collect();
    let mut urns = Vec::with_capacity(owned.len());
    for chunk in owned.chunks(CHUNK_SIZE) {
        if cancel.load(Ordering::Relaxed) {
            return Err(Failure::unavailable("cancelled"));
        }
        match match_chunk(api, timing, chunk, cancel).await {
            Ok(found) => urns.extend(found),
            Err(error) if error.status() == Some(401) => {
                return Err(Failure::new(
                    ImportFailureCode::SessionExpired,
                    "match rejected the session",
                ));
            }
            Err(error) => {
                return Err(Failure::new(
                    ImportFailureCode::SearchUnavailable,
                    error.to_string(),
                ));
            }
        }
    }
    Ok(urns)
}

fn rows_of(index: usize, chunk: &[ExtTrack], urns: Vec<Option<String>>) -> ImportRowChunk {
    let offset = index * CHUNK_SIZE;
    let rows = chunk
        .iter()
        .zip(urns)
        .enumerate()
        .map(|(at, (track, urn))| ImportRow {
            position: offset + at,
            artist: track.artist.clone(),
            title: track.title.clone(),
            finder_query: crate::matcher_finder::finder_query(&track.artist, &track.title),
            urn,
        })
        .collect();
    ImportRowChunk { index, rows }
}

fn record(
    progress: &mut ImportProgress,
    index: usize,
    chunk: &[ExtTrack],
    urns: Vec<Option<String>>,
) -> ImportRowChunk {
    let found = urns.iter().flatten().count();
    progress.found += found;
    progress.not_found += chunk.len() - found;
    rows_of(index, chunk, urns)
}

fn retryable(error: &ApiError) -> bool {
    matches!(error.status(), Some(429 | 500..=599))
}

fn pause_for(error: &ApiError, timing: &Timing, retry: u32) -> Duration {
    let raw = error
        .retry_after()
        .map(Duration::from_secs)
        .unwrap_or_else(|| timing.match_retry_pause * retry);
    raw.min(timing.match_retry_max)
}

pub(crate) async fn match_chunk(
    api: &Api,
    timing: &Timing,
    chunk: &[ExtTrack],
    cancel: &Cancel,
) -> Result<Vec<Option<String>>, ApiError> {
    let body = MatchBody {
        items: chunk
            .iter()
            .map(|track| MatchItem {
                artist: &track.artist,
                title: &track.title,
                duration_ms: track.duration_ms,
            })
            .collect(),
    };
    let mut retries = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(ApiError::Net {
                kind: sc_net::NetKind::Aborted,
                message: "cancelled".to_string(),
            });
        }
        let call = Call::post("/tracks/match")
            .json(&body)
            .timeout(MATCH_TIMEOUT)
            .quiet();
        match api.call::<MatchReply>(call).await {
            Ok(reply) if reply.results.len() == chunk.len() => {
                let urns = reply
                    .results
                    .into_iter()
                    .map(|slot| slot.urn.as_deref().and_then(canonical_track_urn))
                    .collect();
                return Ok(urns);
            }
            Ok(reply) => {
                return Err(ApiError::Decode(format!(
                    "{} results for {} items",
                    reply.results.len(),
                    chunk.len()
                )));
            }
            Err(error) if cancel.load(Ordering::Relaxed) => return Err(error),
            Err(error) if retryable(&error) && retries < RETRIES => {
                retries += 1;
                let pause = pause_for(&error, timing, retries);
                if !pause.is_zero() {
                    tokio::time::sleep(pause).await;
                }
            }
            Err(error) => return Err(error),
        }
    }
}
