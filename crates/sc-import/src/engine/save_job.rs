use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::Instant;

use super::save_history::{Job, history_entry, matched_urns};
use super::state::RuntimeState;
use crate::engine::run::{cut_chars, default_name};
use crate::engine::{Import, Inner, LIKES_TITLE, MAX_TITLE_LENGTH};
use crate::failure::{Failure, ImportFailure, ImportFailureCode};
use crate::save::{SavePlan, add_to_playlist, like_tracks, pending_state_of, save_chunks};
use crate::sync_types::ImportNotice;
use crate::text::{notify_body, notify_title};
use crate::types::{DestinationMode, ImportKind, ImportPhase, ImportResult};
use sc_notify::{Alert, SoundKind};

const STEP_PUBLISH_MS: u64 = 250;

impl Import {
    pub fn save(&self) {
        let order = self.0.settings.read(|s| s.ym_import_order);
        let job = {
            let mut state = self.lock();
            if state.phase != ImportPhase::Review {
                return;
            }
            if let Err(failure) = existing_destination(&state) {
                state.failure = Some(failure);
                self.publish_state_with(&state);
                return;
            }
            let urns = matched_urns(&state.rows, state.kind, order);
            if urns.is_empty() {
                state.failure = Some(ImportFailure::code(ImportFailureCode::SourceEmpty));
                self.publish_state_with(&state);
                return;
            }
            state.phase = ImportPhase::Saving;
            state.failure = None;
            state.save_done = 0;
            state.save_total = urns.len();
            self.publish_state_with(&state);
            Job {
                run_id: state.run,
                owner: state.owner.clone(),
                rows: state.rows.clone(),
                urns,
                kind: state.kind,
                destination: state.destination.clone(),
                title: state.title.clone(),
                stop_requested: state.stop_requested,
                last_request: state.last_request.clone(),
            }
        };
        let weak = Arc::downgrade(&self.0);
        let handle = self
            .0
            .runtime
            .spawn(async move {
                Self::save_job_weak(weak, job).await;
            })
            .abort_handle();
        let mut state = self.lock();
        if let Some(old) = state.save_task.replace(handle) {
            old.abort();
        }
    }

    async fn save_job_weak(weak: Weak<Inner>, job: Job) {
        let (api, library, doc, clock, timing, lang) = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let import = Import(inner);
            (
                import.0.api.clone(),
                import.0.library.clone(),
                import.0.doc.clone(),
                import.0.clock.clone(),
                import.0.timing.clone(),
                import.lang(),
            )
        };
        let run_id = job.run_id;
        let total = job.urns.len();
        let is_active = || {
            weak.upgrade()
                .is_some_and(|inner| Import(inner).lock().run == run_id)
        };
        let started = Instant::now();
        let last = AtomicU64::new(0);
        let on_step = |done: usize| {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let import = Import(inner);
            let mut state = import.lock();
            if state.run != run_id {
                return;
            }
            state.save_done = done;
            let at = started.elapsed().as_millis() as u64;
            if done == total || at.saturating_sub(last.load(Ordering::Relaxed)) >= STEP_PUBLISH_MS {
                last.store(at, Ordering::Relaxed);
                import.publish_state_with(&state);
            }
        };

        let name = {
            let trimmed = cut_chars(job.destination.name.trim(), MAX_TITLE_LENGTH);
            if trimmed.is_empty() {
                default_name(job.kind, "", lang)
            } else {
                trimmed
            }
        };
        let result = match job.destination.mode {
            DestinationMode::Likes => like_tracks(&api, &library, &job.urns, &on_step, &is_active)
                .await
                .map(|count| {
                    plain_result(clock.now_ms(), DestinationMode::Likes, count, Vec::new())
                }),
            DestinationMode::Existing => {
                let playlist_urn = job.destination.playlist_urn.clone().unwrap_or_default();
                add_to_playlist(
                    &api,
                    &library,
                    &playlist_urn,
                    &job.urns,
                    &on_step,
                    &is_active,
                )
                .await
                .map(|count| {
                    plain_result(
                        clock.now_ms(),
                        DestinationMode::Existing,
                        count,
                        vec![playlist_urn],
                    )
                })
            }
            DestinationMode::Create => {
                let saved = save_chunks(
                    &api,
                    &library,
                    &doc,
                    &*clock,
                    &timing,
                    SavePlan {
                        base_title: name.clone(),
                        likes: job.kind == Some(ImportKind::YmLikes) && name == LIKES_TITLE,
                        owner: job.owner.clone(),
                        urns: job.urns.clone(),
                        delete_stale: !job.stop_requested,
                        is_active: &is_active,
                    },
                )
                .await;
                match saved {
                    Ok(None) => return,
                    Ok(Some(res)) => match res.failure {
                        Some(failure) => Err(failure),
                        None => {
                            let pending_state = pending_state_of(&res.waiting, res.needs_relogin);
                            let playlist_urns = res.saved.iter().map(|pl| pl.urn.clone()).collect();
                            Ok(ImportResult {
                                playlist: res.saved.into_iter().next(),
                                playlist_urns,
                                mode: DestinationMode::Create,
                                count: job.urns.len(),
                                pending_state,
                                pending_creates: res.waiting,
                                saved_at: clock.now_ms(),
                                history_id: String::new(),
                            })
                        }
                    },
                    Err(failure) => Err(failure),
                }
            }
        };

        let Some(inner) = weak.upgrade() else {
            return;
        };
        let import = Import(inner);
        match result {
            Ok(result) => import.finish_save(job, name, result),
            Err(failure) => import.fail_save(run_id, failure),
        }
    }

    fn finish_save(&self, job: Job, name: String, mut result: ImportResult) {
        let id = self.0.clock.now_ms().to_string();
        let entry = history_entry(&id, &job, &name, &result);
        result.history_id = id.clone();
        let playlist_urn = result.playlist.as_ref().map(|pl| pl.urn.clone());
        let playlist_title = result.playlist.as_ref().map(|pl| pl.title.clone());
        let saved_count = result.count;
        let notice = ImportNotice::Saved {
            mode: result.mode,
            count: saved_count,
            playlist_urn,
            playlist_title: playlist_title.clone(),
        };
        let lang = self.lang();
        let alert = Alert {
            id: format!("import-saved-{id}"),
            title: Some(notify_title(lang)),
            body: notify_body(lang, saved_count, playlist_title.as_deref()),
            sound: SoundKind::Default,
            group: Some("import".to_string()),
        };
        self.0.notifier.show(alert);
        let mut state = self.lock();
        if state.run != job.run_id {
            return;
        }
        self.0
            .doc
            .update(|stored| stored.add_history(&job.owner, entry));
        self.clear_session(&job.owner);
        state.phase = ImportPhase::Done;
        state.result = Some(result);
        self.0.notice.emit(&notice);
        self.publish_history_with(&state);
        self.publish_state_with(&state);
    }

    fn fail_save(&self, run_id: u64, failure: Failure) {
        tracing::warn!(code = ?failure.code, detail = %failure.detail, "[Import] save failed");
        let mut state = self.lock();
        if state.run != run_id {
            return;
        }
        if failure.code == ImportFailureCode::SessionExpired {
            self.0.auth.note_gap();
        }
        state.phase = ImportPhase::Review;
        state.failure = Some(failure.into_public());
        self.publish_state_with(&state);
    }
}

fn plain_result(
    saved_at: u64,
    mode: DestinationMode,
    count: usize,
    playlist_urns: Vec<String>,
) -> ImportResult {
    ImportResult {
        playlist: None,
        playlist_urns,
        mode,
        count,
        pending_state: None,
        pending_creates: Vec::new(),
        saved_at,
        history_id: String::new(),
    }
}

fn existing_destination(state: &RuntimeState) -> Result<(), ImportFailure> {
    let missing = state.destination.mode == DestinationMode::Existing
        && state
            .destination
            .playlist_urn
            .as_deref()
            .map(str::trim)
            .filter(|urn| !urn.is_empty())
            .is_none();
    if missing {
        return Err(ImportFailure::code(ImportFailureCode::NoPlaylistSelected));
    }
    Ok(())
}
