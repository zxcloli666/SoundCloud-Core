mod playlists;

use std::collections::{HashMap, HashSet};

use sc_api::Api;
use sc_library::{CreateState, Library, PlaylistCreate, PlaylistPlace};
use sc_store::Doc;
use serde_json::Value;

use crate::config::{Clock, Timing};
use crate::failure::{Failure, ImportFailureCode};
use crate::matcher_finder::fetch_tracks_by_urns;
use crate::stored::StoredImport;
use crate::sync_plan::{PLAYLIST_LIMIT, chunk_index_of, chunk_title};
use crate::types::{ImportPendingCreate, ImportPendingState, ImportPlaylist};

pub(crate) use playlists::{
    CreateOutcome, all_playlist_tracks, create_chunk_playlist, create_playlist, fetch_sync_status,
    find_existing_playlists, list_my_playlists, replace_playlist_tracks, segment,
};

pub(crate) struct SavePlan<'a> {
    pub base_title: String,
    pub likes: bool,
    pub owner: String,
    pub urns: Vec<String>,
    pub delete_stale: bool,
    pub is_active: &'a (dyn Fn() -> bool + Send + Sync),
}

pub(crate) struct SaveChunksResult {
    pub saved: Vec<ImportPlaylist>,
    pub waiting: Vec<ImportPendingCreate>,
    pub needs_relogin: bool,
    pub failure: Option<Failure>,
}

pub(crate) fn pending_state_of(
    creates: &[ImportPendingCreate],
    needs_relogin: bool,
) -> Option<ImportPendingState> {
    if creates.is_empty() {
        return None;
    }
    if needs_relogin {
        return Some(ImportPendingState::Relogin);
    }
    if creates
        .iter()
        .any(|create| create.state == CreateState::Failed)
    {
        return Some(ImportPendingState::Failed);
    }
    if creates
        .iter()
        .any(|create| create.state == CreateState::Delayed)
    {
        return Some(ImportPendingState::Delayed);
    }
    Some(ImportPendingState::Queued)
}

pub(crate) async fn save_chunks(
    api: &Api,
    library: &Library,
    doc: &Doc<StoredImport>,
    clock: &dyn Clock,
    timing: &Timing,
    plan: SavePlan<'_>,
) -> Result<Option<SaveChunksResult>, Failure> {
    let owned = doc.read(|stored| stored.owned_for(&plan.owner));
    let existing = find_existing_playlists(api, &plan.base_title, plan.likes, &owned)
        .await
        .map_err(|error| Failure::from_api(&error))?;
    let sync = fetch_sync_status(api).await;
    let mut server_creates: HashMap<String, PlaylistCreate> = HashMap::new();
    for create in sync
        .as_ref()
        .and_then(|s| s.playlist_creates.as_ref())
        .into_iter()
        .flatten()
    {
        server_creates
            .entry(create.title.clone())
            .or_insert_with(|| create.clone());
    }
    let now = clock.now_ms();
    let pending = doc.update(|stored| {
        stored.reconcile_pending(
            &plan.owner,
            &existing,
            sync.as_ref().and_then(|s| s.playlist_creates.as_deref()),
            sync.as_ref().is_some_and(|s| s.playlist_creates_truncated),
            now,
            timing,
        )
    });
    if !(plan.is_active)() {
        return Ok(None);
    }

    let chunks: Vec<&[String]> = plan.urns.chunks(PLAYLIST_LIMIT).collect();
    let mut saved = Vec::new();
    let mut waiting = Vec::new();
    let mut failure: Option<Failure> = None;

    for (index, urns) in chunks.iter().enumerate() {
        let title = chunk_title(&plan.base_title, index);
        let existing_pl = existing.iter().find(|pl| pl.title == title);
        let server = if existing_pl.is_some() {
            None
        } else {
            server_creates.get(&title)
        };
        if let Some(server) = server {
            waiting.push(ImportPendingCreate {
                title,
                target_urn: Some(server.target_urn.clone()),
                state: server.state,
            });
            continue;
        }
        if pending.titles.contains(&title) {
            waiting.push(ImportPendingCreate {
                title,
                target_urn: None,
                state: CreateState::Queued,
            });
            continue;
        }
        let outcome = if let Some(playlist) = existing_pl {
            replace_playlist_tracks(api, timing, &playlist.urn, urns, plan.is_active)
                .await
                .map(|()| CreateOutcome::Created(playlist.clone()))
        } else {
            create_playlist(api, &title, urns).await
        };
        match outcome {
            Ok(CreateOutcome::Created(playlist)) => {
                if existing_pl.is_none() {
                    doc.update(|stored| {
                        stored.remember_owned(&plan.owner, std::slice::from_ref(&playlist.urn));
                    });
                }
                saved.push(playlist);
            }
            Ok(CreateOutcome::Queued { target_urn }) => {
                let queued_at = clock.now_ms();
                doc.update(|stored| {
                    stored.remember_pending(&plan.owner, &title, target_urn.clone(), queued_at);
                });
                waiting.push(ImportPendingCreate {
                    title,
                    target_urn,
                    state: CreateState::Queued,
                });
            }
            Err(error) => {
                tracing::warn!(title = %title, %error, "[Import] saving playlist chunk failed");
                if failure.is_none() {
                    failure = Some(Failure::from_api(&error));
                }
            }
        }
        if !(plan.is_active)() {
            return Ok(None);
        }
    }

    if plan.delete_stale && failure.is_none() && !plan.urns.is_empty() {
        let owned_now = doc.read(|stored| stored.owned_for(&plan.owner));
        let mut deleted = Vec::new();
        for playlist in &existing {
            if let Some(index) = chunk_index_of(&plan.base_title, &playlist.title)
                && index >= chunks.len()
                && owned_now.contains(&playlist.urn)
            {
                let path = format!("/playlists/{}", segment(&playlist.urn));
                if api
                    .call::<Option<Value>>(sc_api::Call::delete(path).quiet())
                    .await
                    .is_ok()
                {
                    deleted.push(playlist.urn.clone());
                }
            }
        }
        if !deleted.is_empty() {
            doc.update(|stored| {
                stored.forget_owned(&plan.owner, &deleted);
            });
        }
        if !(plan.is_active)() {
            return Ok(None);
        }
    }

    let touched: Vec<String> = saved.iter().map(|pl| pl.urn.clone()).collect();
    library.invalidate_playlists(&touched);

    Ok(Some(SaveChunksResult {
        saved,
        waiting,
        needs_relogin: sync.is_some_and(|s| s.needs_relogin),
        failure,
    }))
}

pub(crate) async fn like_tracks(
    api: &Api,
    library: &Library,
    urns: &[String],
    on_step: &(dyn Fn(usize) + Send + Sync),
    is_active: &(dyn Fn() -> bool + Send + Sync),
) -> Result<usize, Failure> {
    let fetched = fetch_tracks_by_urns(api, urns).await;
    if !fetched.is_empty() {
        library.remember_tracks(&fetched);
    }
    let mut done = 0;
    for urn in urns.iter().rev() {
        if !is_active() {
            return Ok(done);
        }
        if !library.like(urn, true).await {
            return Err(Failure::new(
                ImportFailureCode::SaveFailed,
                format!("like failed for {urn}"),
            ));
        }
        done += 1;
        on_step(done);
    }
    library.invalidate_likes();
    Ok(done)
}

pub(crate) async fn add_to_playlist(
    api: &Api,
    library: &Library,
    playlist_urn: &str,
    urns: &[String],
    on_step: &(dyn Fn(usize) + Send + Sync),
    is_active: &(dyn Fn() -> bool + Send + Sync),
) -> Result<usize, Failure> {
    let have: HashSet<String> = all_playlist_tracks(api, playlist_urn)
        .await
        .map_err(|error| Failure::from_api(&error))?
        .into_iter()
        .collect();
    let mut done = urns.iter().filter(|urn| have.contains(*urn)).count();
    let mut outcome = Ok(());
    for urn in urns.iter().filter(|urn| !have.contains(*urn)) {
        if !is_active() {
            break;
        }
        if let Err(error) = library
            .add_to_playlist(playlist_urn, urn, PlaylistPlace::End)
            .await
        {
            let code =
                if error.code == "playlist_revision_conflict" || error.code == "awaiting_sync" {
                    ImportFailureCode::PlaylistNotSynced
                } else {
                    ImportFailureCode::SaveFailed
                };
            outcome = Err(Failure::new(code, error.message));
            break;
        }
        done += 1;
        on_step(done);
    }
    library.invalidate_playlists(&[playlist_urn.to_string()]);
    outcome.map(|()| done)
}
