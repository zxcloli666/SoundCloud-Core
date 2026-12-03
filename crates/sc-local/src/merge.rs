use std::collections::{HashMap, HashSet};

use crate::describe::Scanned;
use crate::fs::{file_name_of, path_key, under_folder};
use crate::local::Local;
use crate::model::{local_urn, track_to_model};
use crate::scan::SKIP_DETAIL_CAP;
use crate::stored::{now_ms, unique_paths};
use crate::sync::put_slice;
use crate::text::import_message;
use crate::types::{LocalImportOutcome, LocalImportResult, LocalImportSkip, LocalSkipReason};

impl Local {
    pub(crate) fn merge_scanned(
        &self,
        mut scanned: Scanned,
        remember_folders: bool,
        scan_start_rev: u64,
    ) -> LocalImportResult {
        let (result, refreshed, orphans) = {
            let mut state = self.lock();
            let mut stored_changed = false;
            let mut missing_changed = false;
            let mut orphan_covers: Vec<(String, u64)> = Vec::new();

            if remember_folders && !scanned.folders.is_empty() {
                let mut folders = state.stored.folders.clone();
                folders.extend(scanned.folders);
                let next = unique_paths(folders);
                if next != state.stored.folders {
                    state.stored.folders = next;
                    stored_changed = true;
                }
            }

            let explicit: HashSet<String> = scanned
                .explicit_paths
                .iter()
                .map(|p| path_key(p))
                .filter(|key| state.excluded_rev.get(key).copied().unwrap_or(0) <= scan_start_rev)
                .collect();
            if !explicit.is_empty() {
                let before = state.stored.excluded.len();
                state
                    .stored
                    .excluded
                    .retain(|p| !explicit.contains(&path_key(p)));
                if state.stored.excluded.len() != before {
                    stored_changed = true;
                }
            }
            let blocked: HashSet<String> =
                state.stored.excluded.iter().map(|p| path_key(p)).collect();

            let mut by_path: HashMap<String, String> = state
                .stored
                .tracks
                .values()
                .map(|track| (path_key(&track.path), track.id.clone()))
                .collect();

            let mut added_ids = Vec::new();
            let mut refreshed_tracks = Vec::new();
            let now = now_ms();

            for mut incoming in scanned.tracks {
                let pkey = path_key(&incoming.path);
                if !remember_folders
                    && !state
                        .stored
                        .folders
                        .iter()
                        .any(|folder| under_folder(&incoming.path, folder))
                {
                    if incoming.cover.is_some() && !state.stored.tracks.contains_key(&incoming.id) {
                        let rev = state.bump_cover_rev(&incoming.id);
                        orphan_covers.push((incoming.id, rev));
                    }
                    continue;
                }
                if blocked.contains(&pkey) {
                    note_skip(
                        &mut scanned.skipped,
                        &mut scanned.skipped_total,
                        &incoming.path,
                        LocalSkipReason::Excluded,
                    );
                    if incoming.cover.is_some() && !state.stored.tracks.contains_key(&incoming.id) {
                        let rev = state.bump_cover_rev(&incoming.id);
                        orphan_covers.push((incoming.id, rev));
                    }
                    continue;
                }
                let matched_id = if state.stored.tracks.contains_key(&incoming.id) {
                    Some(incoming.id.clone())
                } else {
                    by_path.get(&pkey).cloned()
                };
                if let Some(existing_id) = matched_id {
                    let existing = state.stored.tracks.get(&existing_id).unwrap();
                    incoming.id = existing_id.clone();
                    incoming.path = existing.path.clone();
                    incoming.duration_ms = incoming.duration_ms.or(existing.duration_ms);
                    incoming.added_at = existing.added_at;
                    note_skip(
                        &mut scanned.skipped,
                        &mut scanned.skipped_total,
                        &incoming.path,
                        LocalSkipReason::Duplicate,
                    );
                    if existing != &incoming {
                        refreshed_tracks.push(track_to_model(&incoming, state.lang));
                        state.stored.tracks.insert(existing_id.clone(), incoming);
                        state.touch_track(&existing_id);
                        stored_changed = true;
                    }
                    if state.missing.remove(&existing_id) {
                        state.touch_track(&existing_id);
                        missing_changed = true;
                    }
                } else {
                    let id = incoming.id.clone();
                    incoming.added_at = now;
                    state.missing.remove(&id);
                    state.touch_track(&id);
                    by_path.insert(pkey, id.clone());
                    refreshed_tracks.push(track_to_model(&incoming, state.lang));
                    state.stored.tracks.insert(id.clone(), incoming);
                    added_ids.push(id);
                    stored_changed = true;
                }
            }

            if !added_ids.is_empty() {
                let mut next_order = added_ids.clone();
                next_order.extend(std::mem::take(&mut state.stored.order));
                state.stored.order = next_order;
            }

            if stored_changed || missing_changed {
                self.persist_and_sync(&mut state, stored_changed);
            }

            state.import_seq += 1;
            let outcome = if !added_ids.is_empty() {
                LocalImportOutcome::Added
            } else if scanned.failed_total > 0 && scanned.skipped_total == 0 {
                LocalImportOutcome::Failed
            } else {
                LocalImportOutcome::NothingNew
            };
            let added_urns = added_ids.iter().map(|id| local_urn(id)).collect();
            let message = import_message(state.lang, outcome, added_ids.len());
            let result = LocalImportResult {
                seq: state.import_seq,
                outcome,
                added_ids,
                added_urns,
                skipped: scanned.skipped,
                skipped_total: scanned.skipped_total,
                failed: scanned.failed,
                failed_total: scanned.failed_total,
                message,
            };
            state.import.scanning = None;
            state.import.last = Some(result.clone());
            put_slice(&self.0.import, state.import.clone());
            (result, refreshed_tracks, orphan_covers)
        };

        self.forget_covers(orphans);
        if let Some(player) = &self.0.player
            && !refreshed.is_empty()
        {
            player.replace_tracks(refreshed);
        }
        result
    }
}

fn note_skip(
    skipped: &mut Vec<LocalImportSkip>,
    skipped_total: &mut usize,
    path: &str,
    reason: LocalSkipReason,
) {
    *skipped_total += 1;
    if skipped.len() < SKIP_DETAIL_CAP {
        skipped.push(LocalImportSkip {
            name: file_name_of(path),
            reason,
        });
    }
}
