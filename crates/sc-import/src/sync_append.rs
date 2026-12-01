use std::collections::HashSet;

use sc_api::Api;
use sc_library::{Library, PlaylistPlace};
use sc_store::Doc;

use crate::config::{Clock, Timing};
use crate::failure::{Failure, ImportFailureCode};
use crate::save::{
    all_playlist_tracks, create_chunk_playlist, fetch_sync_status, like_tracks, list_my_playlists,
};
use crate::stored::{StoredImport, StoredSyncEntry};
use crate::sync_plan::plan_append;
use crate::sync_run::CurrentTarget;
use crate::sync_types::ImportSyncTarget;

async fn add_to(
    library: &Library,
    playlist: &str,
    urns: &[String],
    alive: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(), Failure> {
    for urn in urns {
        if !alive() {
            return Err(Failure::unavailable("stopped"));
        }
        library
            .add_to_playlist(playlist, urn, PlaylistPlace::End)
            .await
            .map_err(|error| {
                let code = if error.code == "playlist_revision_conflict"
                    || error.code == "awaiting_sync"
                {
                    ImportFailureCode::PlaylistNotSynced
                } else {
                    ImportFailureCode::SaveFailed
                };
                Failure::new(code, error.message)
            })?;
    }
    Ok(())
}

pub(crate) struct AppendCtx<'a> {
    pub api: &'a Api,
    pub library: &'a Library,
    pub doc: &'a Doc<StoredImport>,
    pub clock: &'a dyn Clock,
    pub timing: &'a Timing,
    pub owner: &'a str,
    pub alive: &'a (dyn Fn() -> bool + Send + Sync),
}

async fn open_chunk(ctx: &AppendCtx<'_>, title: &str, urns: &[String]) -> Result<String, Failure> {
    let AppendCtx {
        api,
        library,
        doc,
        clock,
        timing,
        owner,
        alive,
    } = *ctx;
    let existing = list_my_playlists(api)
        .await
        .map_err(|error| Failure::from_api(&error))?;
    if let Some(found) = existing.iter().find(|pl| pl.title == title) {
        let have: HashSet<String> = all_playlist_tracks(api, &found.urn)
            .await
            .map_err(|error| Failure::from_api(&error))?
            .into_iter()
            .collect();
        let missing: Vec<String> = urns
            .iter()
            .filter(|urn| !have.contains(*urn))
            .cloned()
            .collect();
        add_to(library, &found.urn, &missing, alive).await?;
        return Ok(found.urn.clone());
    }
    let sync = fetch_sync_status(api).await;
    let now = clock.now_ms();
    let pending = doc.update(|stored| {
        stored.reconcile_pending(
            owner,
            &existing,
            sync.as_ref().and_then(|s| s.playlist_creates.as_deref()),
            sync.as_ref().is_some_and(|s| s.playlist_creates_truncated),
            now,
            timing,
        )
    });
    if pending.titles.contains(title) {
        return Err(Failure::new(
            ImportFailureCode::PlaylistNotSynced,
            "chunk playlist creation still pending",
        ));
    }
    let made = create_chunk_playlist(api, doc, clock, owner, title, urns)
        .await
        .map_err(|error| Failure::from_api(&error))?;
    let Some(playlist) = made else {
        return Err(Failure::new(
            ImportFailureCode::PlaylistNotSynced,
            "chunk playlist creation queued",
        ));
    };
    Ok(playlist.urn)
}

pub(crate) async fn append(
    ctx: &AppendCtx<'_>,
    entry: &StoredSyncEntry,
    current: &CurrentTarget,
    urns: &[String],
    on_chunk: &(dyn Fn(String) + Send + Sync),
) -> Result<(), Failure> {
    let AppendCtx {
        api,
        library,
        alive,
        ..
    } = *ctx;
    if urns.is_empty() {
        return Ok(());
    }
    if matches!(entry.target, ImportSyncTarget::Likes) {
        like_tracks(api, library, urns, &|_| {}, alive).await?;
        return Ok(());
    }
    let mut touched = Vec::new();
    for step in plan_append(&entry.base_title, &current.chunks, urns) {
        if let Some(urn) = step.urn {
            add_to(library, &urn, &step.urns, alive).await?;
            touched.push(urn);
        } else {
            let created = open_chunk(ctx, &step.title, &step.urns).await?;
            touched.push(created.clone());
            on_chunk(created);
        }
    }
    library.invalidate_playlists(&touched);
    Ok(())
}
