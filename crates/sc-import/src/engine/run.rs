use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use super::state::{RuntimeState, eta_ms, reading_progress};
use crate::engine::{
    Import, Inner, LIKES_TITLE, MAX_TITLE_LENGTH, SPOTIFY_LIKES_TITLE, VK_LIKES_TITLE,
};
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
        state.progress = Some(reading_progress());
        self.publish_state_with(&state);
        drop(state);
        self.clear_session(&owner);

        let weak = Arc::downgrade(&self.0);
        let env = RunEnv {
            net: self.0.net.clone(),
            api: self.0.api.clone(),
            endpoints: self.0.endpoints.clone(),
            timing: self.0.timing.clone(),
        };
        self.0.runtime.spawn(async move {
            let resolved = {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let import = Import(inner);
                import.resolve_request_token(&request).await
            };
            let Some(inner) = weak.upgrade() else {
                return;
            };
            if Import(inner).lock().epoch != epoch {
                return;
            }
            run_job_weak(weak, env, run_id, resolved, cancel).await;
        });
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

struct RunEnv {
    net: sc_net::Net,
    api: sc_api::Api,
    endpoints: crate::config::Endpoints,
    timing: crate::config::Timing,
}

async fn run_job_weak(
    weak: Weak<Inner>,
    env: RunEnv,
    run_id: u64,
    request: ImportRequest,
    cancel: Arc<AtomicBool>,
) {
    let RunEnv {
        net,
        api,
        endpoints,
        timing,
    } = env;
    let on_read = |current: usize, total: usize| {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let import = Import(inner);
        let mut state = import.lock();
        if state.run != run_id {
            return;
        }
        state.progress = Some(ImportProgress {
            stage: ImportStage::Reading,
            current,
            total,
            ..reading_progress()
        });
        import.publish_state_with(&state);
    };

    let list = match read(&net, &endpoints, &timing, &request, &cancel, &on_read).await {
        Ok(list) if !cancel.load(Ordering::Relaxed) => list,
        Ok(_) => {
            if let Some(inner) = weak.upgrade() {
                Import(inner).finish_run(run_id, None);
            }
            return;
        }
        Err(_) if cancel.load(Ordering::Relaxed) => {
            if let Some(inner) = weak.upgrade() {
                Import(inner).finish_run(run_id, None);
            }
            return;
        }
        Err(failure) => {
            if let Some(inner) = weak.upgrade() {
                Import(inner).finish_run(run_id, Some(failure));
            }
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
        eta_ms: None,
    };
    {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let import = Import(inner);
        let mut state = import.lock();
        if state.run != run_id {
            return;
        }
        state.progress = Some(progress.clone());
        import.publish_state_with(&state);
    }

    let on_chunk = |chunk: ImportRowChunk, latest: &ImportProgress| {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let import = Import(inner);
        let urns: Vec<String> = chunk
            .rows
            .iter()
            .filter_map(|row| row.urn.clone())
            .collect();
        let epoch = {
            let mut state = import.lock();
            if state.run != run_id {
                return;
            }
            state.rows.extend(chunk.rows.clone());
            state.rows.sort_by_key(|row| row.position);
            let mut next = latest.clone();
            next.eta_ms = eta_ms(
                state.started_at,
                import.0.clock.now_ms(),
                next.current,
                next.total,
            );
            state.progress = Some(next);
            import.publish_chunk(&mut state, chunk);
            import.publish_state_with(&state);
            state.epoch
        };
        if !urns.is_empty() {
            import.remember_details(epoch, urns);
        }
    };

    let failure = match_list(&api, &timing, &list, &cancel, &mut progress, &on_chunk)
        .await
        .err();
    let Some(inner) = weak.upgrade() else {
        return;
    };
    let import = Import(inner);
    {
        let mut state = import.lock();
        if state.run != run_id {
            return;
        }
        progress.eta_ms = None;
        state.progress = Some(progress);
    }
    import.finish_run(run_id, failure);
}

fn kind_of(request: &ImportRequest) -> ImportKind {
    match request {
        ImportRequest::YmLikes { .. } => ImportKind::YmLikes,
        ImportRequest::YmPlaylist { .. } => ImportKind::YmPlaylist,
        ImportRequest::SpotifyLikes { .. } => ImportKind::SpotifyLikes,
        ImportRequest::SpotifyPlaylist { .. } => ImportKind::SpotifyPlaylist,
        ImportRequest::VkLikes { .. } => ImportKind::VkLikes,
        ImportRequest::VkPlaylist { .. } => ImportKind::VkPlaylist,
        ImportRequest::Text { .. } => ImportKind::Text,
        ImportRequest::Link { url, .. } => detect(url)
            .as_ref()
            .map(Source::kind)
            .map(ImportKind::from)
            .unwrap_or(ImportKind::Text),
    }
}

pub(crate) fn default_name(kind: Option<ImportKind>, title: &str, lang: sc_i18n::Lang) -> String {
    match kind {
        Some(ImportKind::YmLikes) => return LIKES_TITLE.to_string(),
        Some(ImportKind::SpotifyLikes) => return SPOTIFY_LIKES_TITLE.to_string(),
        Some(ImportKind::VkLikes) => return VK_LIKES_TITLE.to_string(),
        _ => {}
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
