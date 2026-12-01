use std::collections::HashSet;
use std::time::Duration;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use sc_api::{Api, ApiError, Call};
use sc_library::SyncStatus;
use sc_model::canonical_track_urn;
use sc_net::NetKind;
use sc_store::Doc;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::config::{Clock, Timing};
use crate::stored::StoredImport;
use crate::sync_plan::chunk_index_of;
use crate::types::ImportPlaylist;

const PLAYLIST_CONFLICT_RETRIES: u32 = 3;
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
struct PlaylistsPage {
    collection: Vec<RawPlaylist>,
    has_more: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawPlaylist {
    urn: String,
    title: String,
    track_count: u32,
    artwork_url: Option<String>,
    permalink_url: String,
    user: RawUser,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawUser {
    username: String,
}

impl RawPlaylist {
    fn into_public(self) -> Option<ImportPlaylist> {
        if self.urn.is_empty() || self.title.is_empty() {
            return None;
        }
        Some(ImportPlaylist {
            urn: self.urn,
            title: self.title,
            track_count: self.track_count,
            artwork_url: self.artwork_url,
            permalink_url: self.permalink_url,
            username: self.user.username,
        })
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct TracksSyncPage {
    sync: TracksSyncMeta,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct TracksSyncMeta {
    projection_revision: u64,
}

pub(crate) enum CreateOutcome {
    Created(ImportPlaylist),
    Queued { target_urn: Option<String> },
}

pub(crate) fn segment(raw: &str) -> String {
    utf8_percent_encode(raw, COMPONENT).to_string()
}

pub(crate) async fn list_my_playlists(api: &Api) -> Result<Vec<ImportPlaylist>, ApiError> {
    let mut all = Vec::new();
    for page in 0u32.. {
        let call = Call::get("/me/playlists")
            .query("limit", 200)
            .query("page", page)
            .quiet();
        let res: PlaylistsPage = api.call(call).await?;
        all.extend(
            res.collection
                .into_iter()
                .filter_map(RawPlaylist::into_public),
        );
        if !res.has_more {
            break;
        }
    }
    Ok(all)
}

pub(crate) async fn fetch_sync_status(api: &Api) -> Option<SyncStatus> {
    let call = Call::get("/me/sync").silent(&[404]).quiet();
    api.call::<SyncStatus>(call).await.ok()
}

pub(crate) async fn find_existing_playlists(
    api: &Api,
    base: &str,
    likes: bool,
    owned: &HashSet<String>,
) -> Result<Vec<ImportPlaylist>, ApiError> {
    let all = list_my_playlists(api).await?;
    Ok(all
        .into_iter()
        .filter(|pl| {
            chunk_index_of(base, &pl.title).is_some() && (likes || owned.contains(&pl.urn))
        })
        .collect())
}

pub(crate) async fn replace_playlist_tracks(
    api: &Api,
    timing: &Timing,
    playlist_urn: &str,
    urns: &[String],
    is_active: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(), ApiError> {
    let path = format!("/playlists/{}", segment(playlist_urn));
    for retry in 0u32.. {
        let sync_call = Call::get(format!("{path}/tracks"))
            .query("limit", 1)
            .query("page", 0)
            .quiet();
        let page: TracksSyncPage = api.call(sync_call).await?;
        let tracks: Vec<Value> = urns.iter().map(|urn| json!({ "urn": urn })).collect();
        let body = json!({
            "playlist": { "tracks": tracks },
            "expectedProjectionRevision": page.sync.projection_revision,
        });
        let put = Call::put(format!("{path}?replace=true"))
            .json(&body)
            .silent(&[409])
            .quiet();
        match api.call::<Option<Value>>(put).await {
            Ok(_) => return Ok(()),
            Err(error) if error.status() == Some(409) && retry < PLAYLIST_CONFLICT_RETRIES => {
                let wait = error
                    .retry_after()
                    .map(Duration::from_secs)
                    .unwrap_or(timing.conflict_retry_pause)
                    .min(timing.match_retry_max);
                if !wait.is_zero() {
                    tokio::time::sleep(wait).await;
                }
                if !is_active() {
                    return Err(ApiError::Net {
                        kind: NetKind::Aborted,
                        message: "cancelled".to_string(),
                    });
                }
            }
            Err(error) => return Err(error),
        }
    }
    unreachable!()
}

pub(crate) async fn create_playlist(
    api: &Api,
    title: &str,
    urns: &[String],
) -> Result<CreateOutcome, ApiError> {
    let tracks: Vec<Value> = urns.iter().map(|urn| json!({ "urn": urn })).collect();
    let body = json!({
        "playlist": {
            "title": title,
            "sharing": "private",
            "tracks": tracks,
        }
    });
    let value: Value = api
        .call(Call::post("/playlists").json(&body).quiet())
        .await?;
    if value.get("status").and_then(Value::as_str) == Some("queued") {
        let target_urn = value
            .get("targetUrn")
            .and_then(Value::as_str)
            .map(str::to_string);
        return Ok(CreateOutcome::Queued { target_urn });
    }
    if let Ok(raw) = serde_json::from_value::<RawPlaylist>(value.clone())
        && let Some(playlist) = raw.into_public()
    {
        return Ok(CreateOutcome::Created(playlist));
    }
    let target_urn = value
        .get("targetUrn")
        .and_then(Value::as_str)
        .map(str::to_string);
    Ok(CreateOutcome::Queued { target_urn })
}

pub(crate) async fn create_chunk_playlist(
    api: &Api,
    doc: &Doc<StoredImport>,
    clock: &dyn Clock,
    owner: &str,
    title: &str,
    urns: &[String],
) -> Result<Option<ImportPlaylist>, ApiError> {
    match create_playlist(api, title, urns).await? {
        CreateOutcome::Created(playlist) => {
            doc.update(|stored| {
                stored.remember_owned(owner, std::slice::from_ref(&playlist.urn));
            });
            Ok(Some(playlist))
        }
        CreateOutcome::Queued { target_urn } => {
            let now = clock.now_ms();
            doc.update(|stored| {
                stored.remember_pending(owner, title, target_urn, now);
            });
            Ok(None)
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct PlaylistTracksPage {
    collection: Vec<TrackUrnOnly>,
    has_more: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct TrackUrnOnly {
    urn: String,
}

pub(crate) async fn all_playlist_tracks(
    api: &Api,
    playlist_urn: &str,
) -> Result<Vec<String>, ApiError> {
    let path = format!("/playlists/{}/tracks", segment(playlist_urn));
    let mut urns = Vec::new();
    for page in 0u32.. {
        let call = Call::get(path.clone())
            .query("limit", 200)
            .query("page", page)
            .quiet();
        let res: PlaylistTracksPage = api.call(call).await?;
        urns.extend(
            res.collection
                .into_iter()
                .filter_map(|track| canonical_track_urn(&track.urn)),
        );
        if !res.has_more {
            break;
        }
    }
    Ok(urns)
}
