use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::state::RuntimeState;
use crate::engine::{Import, LIKES_TITLE, MAX_TITLE_LENGTH};
use crate::failure::{Failure, ImportFailureCode};
use crate::matcher::match_list;
use crate::source::{Source, detect, read};
use crate::sync_plan::strip_token;
use crate::text::default_title;
use crate::types::{
    ImportKind, ImportPhase, ImportProgress, ImportRequest, ImportRowChunk, ImportStage,
};

impl Import {
    pub fn start(&self, request: ImportRequest) {
        let state = self.lock();
        if !matches!(state.phase, ImportPhase::Idle | ImportPhase::Error) {
            return;
        }
        self.launch(state, request);
    }

    pub fn retry(&self) {
        let state = self.lock();
        let retryable = state.phase == ImportPhase::Error
            || (state.phase == ImportPhase::Review && state.failure.is_some());
        let Some(request) = state.last_request.clone().filter(|_| retryable) else {
            return;
        };
        self.launch(state, request);
    }

    pub(super) fn launch(
        &self,
        mut state: std::sync::MutexGuard<'_, RuntimeState>,
        request: ImportRequest,
    ) {
        let cancel = Arc::new(AtomicBool::new(false));
        if let Some(old) = state.cancel.replace(cancel.clone()) {
            old.store(true, Ordering::Relaxed);
        }
        if let Some(timer) = state.persist_timer.take() {
            timer.abort();
        }
        state.run += 1;
        let run_id = state.run;
        let epoch = state.epoch;
        let owner = state.owner.clone();
        self.remove_chunks(&mut state);
        state.reset_run();
        state.phase = ImportPhase::Running;
        state.kind = Some(kind_of(&request));
        state.started_at = self.0.clock.now_ms();
        state.last_request = Some(strip_token(&request));
        state.progress = Some(ImportProgress::reading());
        self.publish_state_with(&state);
        drop(state);
        self.clear_session(&owner);

        let import = self.clone();
        self.0.runtime.spawn(async move {
            let resolved = import.resolve_request_token(&request).await;
            if import.lock().epoch != epoch {
                return;
            }
            import.run_job(run_id, resolved, cancel).await;
        });
    }

    async fn run_job(&self, run_id: u64, request: ImportRequest, cancel: Arc<AtomicBool>) {
        let on_read = |current: usize, total: usize| {
            let mut state = self.lock();
            if state.run != run_id {
                return;
            }
            state.progress = Some(ImportProgress {
                stage: ImportStage::Reading,
                current,
                total,
                ..ImportProgress::reading()
            });
            self.publish_state_with(&state);
        };

        let list = match read(
            &self.0.net,
            &self.0.endpoints,
            &self.0.timing,
            &request,
            &cancel,
            &on_read,
        )
        .await
        {
            Ok(list) if !cancel.load(Ordering::Relaxed) => list,
            Ok(_) => {
                self.finish_run(run_id, None);
                return;
            }
            Err(_) if cancel.load(Ordering::Relaxed) => {
                self.finish_run(run_id, None);
                return;
            }
            Err(failure) => {
                self.finish_run(run_id, Some(failure));
                return;
            }
        };

        let mut progress = ImportProgress {
            stage: ImportStage::Matching,
            title: list.title.clone(),
            total: list.tracks.len(),
            current: 0,
            found: 0,
            not_found: 0,
            errors: 0,
            partial: list.partial,
        };
        {
            let mut state = self.lock();
            if state.run != run_id {
                return;
            }
            state.progress = Some(progress.clone());
            self.publish_state_with(&state);
        }

        let on_chunk = |chunk: ImportRowChunk, latest: &ImportProgress| {
            let urns: Vec<String> = chunk
                .rows
                .iter()
                .filter_map(|row| row.urn.clone())
                .collect();
            let epoch = {
                let mut state = self.lock();
                if state.run != run_id {
                    return;
                }
                state.rows.extend(chunk.rows.clone());
                state.rows.sort_by_key(|row| row.position);
                state.progress = Some(latest.clone());
                self.publish_chunk(&mut state, chunk);
                self.publish_state_with(&state);
                state.epoch
            };
            if !urns.is_empty() {
                self.remember_details(epoch, urns);
            }
        };

        let failure = match_list(
            &self.0.api,
            &self.0.timing,
            &list,
            &cancel,
            &mut progress,
            &on_chunk,
        )
        .await
        .err();
        {
            let mut state = self.lock();
            if state.run != run_id {
                return;
            }
            state.progress = Some(progress);
        }
        self.finish_run(run_id, failure);
    }

    fn finish_run(&self, run_id: u64, failure: Option<Failure>) {
        if let Some(failure) = &failure {
            tracing::warn!(code = ?failure.code, detail = %failure.detail, "[Import] run failed");
        }
        let lang = self.lang();
        let should_persist = {
            let mut state = self.lock();
            if state.run != run_id {
                return;
            }
            if failure
                .as_ref()
                .is_some_and(|f| f.code == ImportFailureCode::SessionExpired)
            {
                self.0.auth.note_gap();
            }
            state.cancel = None;
            let title = state
                .progress
                .as_ref()
                .map(|p| p.title.clone())
                .unwrap_or_default();
            let persist = if state.rows.is_empty() {
                state.phase = if failure.is_some() {
                    ImportPhase::Error
                } else {
                    ImportPhase::Idle
                };
                state.failure = failure.map(Failure::into_public);
                false
            } else {
                state.phase = ImportPhase::Review;
                state.title = title.clone();
                state.failure = failure.map(Failure::into_public);
                state.destination.name = default_name(state.kind, &title, lang);
                true
            };
            self.publish_state_with(&state);
            persist
        };
        if should_persist {
            self.schedule_persist_session();
        }
    }
}

fn kind_of(request: &ImportRequest) -> ImportKind {
    match request {
        ImportRequest::YmLikes { .. } => ImportKind::YmLikes,
        ImportRequest::YmPlaylist { .. } => ImportKind::YmPlaylist,
        ImportRequest::Text { .. } => ImportKind::Text,
        ImportRequest::Link { url, .. } => detect(url)
            .as_ref()
            .map(Source::kind)
            .map(ImportKind::from)
            .unwrap_or(ImportKind::Text),
    }
}

pub(crate) fn default_name(kind: Option<ImportKind>, title: &str, lang: sc_i18n::Lang) -> String {
    if kind == Some(ImportKind::YmLikes) {
        return LIKES_TITLE.to_string();
    }
    let trimmed = title.trim();
    let raw = if trimmed.is_empty() {
        default_title(lang)
    } else {
        trimmed.to_string()
    };
    cut_chars(&raw, MAX_TITLE_LENGTH)
}

pub(crate) fn cut_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}
