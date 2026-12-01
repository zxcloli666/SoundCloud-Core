use std::collections::HashSet;

use sc_settings::YmImportOrder;

use crate::engine::MAX_TITLE_LENGTH;
use crate::engine::run::cut_chars;
use crate::stored::rerunnable;
use crate::sync_plan::{sync_source_of, syncable};
use crate::sync_types::{ImportHistoryEntry, ImportSyncSource, ImportSyncTarget};
use crate::types::{
    DestinationMode, ImportDestination, ImportKind, ImportRequest, ImportResult, ImportRow,
};

pub(super) struct Job {
    pub run_id: u64,
    pub owner: String,
    pub rows: Vec<ImportRow>,
    pub urns: Vec<String>,
    pub kind: Option<ImportKind>,
    pub destination: ImportDestination,
    pub title: String,
    pub stop_requested: bool,
    pub last_request: Option<ImportRequest>,
}

pub(super) fn matched_urns(
    rows: &[ImportRow],
    kind: Option<ImportKind>,
    ym_order: YmImportOrder,
) -> Vec<String> {
    let mut ordered = rows.to_vec();
    ordered.sort_by_key(|row| row.position);
    let mut seen = HashSet::new();
    let mut unique: Vec<String> = ordered
        .into_iter()
        .filter_map(|row| row.urn)
        .filter(|urn| seen.insert(urn.clone()))
        .collect();
    if kind == Some(ImportKind::YmLikes) && ym_order == YmImportOrder::Oldest {
        unique.reverse();
    }
    unique
}

pub(super) fn history_entry(
    id: &str,
    job: &Job,
    saved_name: &str,
    result: &ImportResult,
) -> ImportHistoryEntry {
    let shown = match result.mode {
        DestinationMode::Create => saved_name.to_string(),
        _ if job.destination.name.trim().is_empty() => job.title.clone(),
        _ => cut_chars(job.destination.name.trim(), MAX_TITLE_LENGTH),
    };
    let request = job.last_request.as_ref();
    ImportHistoryEntry {
        id: id.to_string(),
        at: result.saved_at,
        kind: job.kind.unwrap_or(ImportKind::Text),
        title: shown,
        total: job.rows.len(),
        found: job.rows.iter().filter(|row| row.urn.is_some()).count(),
        request: request.and_then(rerunnable),
        playlist_urn: result.playlist.as_ref().map(|pl| pl.urn.clone()),
        sync: history_sync_source(request, result),
    }
}

fn history_sync_source(
    request: Option<&ImportRequest>,
    result: &ImportResult,
) -> Option<ImportSyncSource> {
    let request = request?;
    if !syncable(request) {
        return None;
    }
    match result.mode {
        DestinationMode::Likes => Some(sync_source_of(request, ImportSyncTarget::Likes)),
        DestinationMode::Create | DestinationMode::Existing => {
            if result.playlist_urns.is_empty() {
                None
            } else {
                Some(sync_source_of(
                    request,
                    ImportSyncTarget::Playlist {
                        urns: result.playlist_urns.clone(),
                    },
                ))
            }
        }
    }
}
