use std::collections::HashSet;
use std::sync::atomic::AtomicBool;

use sc_api::{Api, Call};
use sc_library::Library;
use sc_model::canonical_track_urn;
use sc_net::Net;
use serde::Deserialize;

use crate::config::{Endpoints, Timing};
use crate::failure::{Failure, ImportFailureCode};
use crate::matcher::match_quiet;
use crate::save::{all_playlist_tracks, segment};
use crate::source::read;
use crate::stored::StoredSyncEntry;
use crate::sync_plan::{ChunkSlot, Ledger, appendable, fresh, key, reconcile, with_token};
use crate::sync_types::ImportSyncTarget;
use crate::types::ImportRequest;

#[derive(Deserialize, Default)]
#[serde(default)]
struct PlaylistTitle {
    title: String,
}

pub(crate) struct CurrentTarget {
    pub urns: Vec<String>,
    pub chunks: Vec<ChunkSlot>,
}

pub(crate) struct PullOutput {
    pub seen: Vec<String>,
    pub added: Vec<String>,
    pub latest: Vec<String>,
    pub removed: Vec<String>,
    pub to_add: Vec<String>,
}

pub(crate) async fn title_of(api: &Api, playlist_urn: &str) -> Result<String, Failure> {
    let path = format!("/playlists/{}", segment(playlist_urn));
    let pl: PlaylistTitle = api
        .call(Call::get(path).quiet())
        .await
        .map_err(|error| Failure::from_api(&error))?;
    Ok(pl.title)
}

pub(crate) async fn current_of(
    api: &Api,
    library: &Library,
    target: &ImportSyncTarget,
) -> Result<CurrentTarget, Failure> {
    match target {
        ImportSyncTarget::Playlist { urns: target_urns } => {
            let mut chunks = Vec::with_capacity(target_urns.len());
            let mut urns = Vec::new();
            for urn in target_urns {
                let tracks = all_playlist_tracks(api, urn)
                    .await
                    .map_err(|error| Failure::from_api(&error))?;
                chunks.push(ChunkSlot {
                    urn: urn.clone(),
                    count: tracks.len(),
                });
                urns.extend(tracks);
            }
            Ok(CurrentTarget { urns, chunks })
        }
        ImportSyncTarget::Likes => {
            library.invalidate_likes();
            let likes = library
                .all_liked()
                .await
                .map_err(|error| Failure::from_api(&error))?;
            if !likes.complete {
                return Err(Failure::new(
                    ImportFailureCode::SearchUnavailable,
                    "liked tracks snapshot incomplete",
                ));
            }
            Ok(CurrentTarget {
                urns: likes
                    .tracks
                    .iter()
                    .filter_map(|track| canonical_track_urn(&track.urn))
                    .collect(),
                chunks: Vec::new(),
            })
        }
    }
}

pub(crate) struct PullCtx<'a> {
    pub net: &'a Net,
    pub api: &'a Api,
    pub endpoints: &'a Endpoints,
    pub timing: &'a Timing,
    pub cancel: &'a AtomicBool,
}

pub(crate) async fn pull(
    ctx: &PullCtx<'_>,
    entry: &StoredSyncEntry,
    token: Option<&str>,
    current: &[String],
    baseline: bool,
) -> Result<PullOutput, Failure> {
    let PullCtx {
        net,
        api,
        endpoints,
        timing,
        cancel,
    } = *ctx;
    let request: ImportRequest = with_token(&entry.request, token);
    let list = read(net, endpoints, timing, &request, cancel, &|_, _| {}).await?;

    let mut seen = entry.seen.clone();
    let known: HashSet<String> = seen.iter().cloned().collect();
    let current_set: HashSet<String> = current
        .iter()
        .filter_map(|urn| canonical_track_urn(urn))
        .collect();
    let ledger = reconcile(
        Ledger {
            added: entry.added.clone(),
            latest: entry.latest.clone(),
            removed: entry.removed.clone(),
        },
        &current_set,
    );

    let new_tracks = if baseline {
        Vec::new()
    } else {
        fresh(&list.tracks, &known)
    };
    let matched = if new_tracks.is_empty() {
        Vec::new()
    } else {
        match_quiet(api, timing, &new_tracks, cancel).await?
    };
    let to_add = appendable(matched, &ledger, &current_set);

    let mut seen_set = known;
    for track in &list.tracks {
        let track_key = key(track);
        if seen_set.insert(track_key.clone()) {
            seen.push(track_key);
        }
    }
    let mut added = ledger.added;
    added.extend(to_add.iter().cloned());
    Ok(PullOutput {
        seen,
        added,
        latest: to_add.clone(),
        removed: ledger.removed,
        to_add,
    })
}
