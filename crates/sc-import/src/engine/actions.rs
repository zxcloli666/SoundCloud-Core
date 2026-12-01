use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use sc_app::{FileFilter, OpenSpec, PickKind, PickText};
use sc_model::{Track, canonical_track_urn};
use sc_rpc::RpcError;
use sc_store::Error as StoreError;

use crate::engine::{Import, code_str};
use crate::failure::ImportFailureCode;
use crate::matcher::CHUNK_SIZE;
use crate::matcher_finder::find_tracks;
use crate::source::text::preview;
use crate::source::ym::{Ym, clean_token};
use crate::source::{Source, detect};
use crate::sync_plan::syncable;
use crate::sync_types::ImportNotice;
use crate::text::{list_files_label, pick_list_title};
use crate::types::{
    ImportDestinationPatch, ImportFilePreview, ImportPhase, ImportPrefill, ImportRequest,
    ImportRowChunk, ImportSourceKind, TextPreview, YmLibrary,
};

const MAX_LIST_FILE_BYTES: u64 = 2 * 1024 * 1024;

impl Import {
    pub fn detect(&self, input: &str) -> Option<ImportSourceKind> {
        detect(input).as_ref().map(Source::kind)
    }

    pub fn text_preview(&self, text: &str) -> TextPreview {
        preview(text)
    }

    pub fn syncable(&self, request: &ImportRequest) -> bool {
        syncable(request)
    }

    pub fn open_dialog(&self, prefill: Option<ImportPrefill>) {
        let mut state = self.lock();
        state.dialog_open = true;
        if let Some(prefill) = prefill {
            state.prefill = Some(prefill);
        }
        self.publish_state_with(&state);
    }

    pub fn close_dialog(&self) {
        let mut state = self.lock();
        state.dialog_open = false;
        self.publish_state_with(&state);
    }

    pub fn set_destination(&self, patch: ImportDestinationPatch) {
        {
            let mut state = self.lock();
            if state.phase != ImportPhase::Review {
                return;
            }
            if let Some(mode) = patch.mode {
                state.destination.mode = mode;
            }
            if let Some(name) = patch.name {
                state.destination.name = name;
            }
            if let Some(urn) = patch.playlist_urn {
                state.destination.playlist_urn = urn;
            }
            self.publish_state_with(&state);
        }
        self.schedule_persist_session();
    }

    pub fn set_match(&self, position: usize, track_urn: Option<String>, track: Option<Track>) {
        let target_urn = match (&track, &track_urn) {
            (Some(track), _) => Some(track.urn.clone()),
            (None, Some(urn)) => match canonical_track_urn(urn) {
                Some(canonical) => Some(canonical),
                None => return,
            },
            (None, None) => None,
        };
        {
            let mut state = self.lock();
            if !matches!(state.phase, ImportPhase::Review | ImportPhase::Running) {
                return;
            }
            let Some(row) = state.rows.iter_mut().find(|r| r.position == position) else {
                return;
            };
            if row.urn == target_urn {
                return;
            }
            row.urn = target_urn;
            let chunk_index = position / CHUNK_SIZE;
            let start = chunk_index * CHUNK_SIZE;
            let end = state.rows.len().min(start + CHUNK_SIZE);
            let chunk = ImportRowChunk {
                index: chunk_index,
                rows: state.rows[start..end].to_vec(),
            };
            self.publish_chunk(&mut state, chunk);
            self.publish_state_with(&state);
        }
        if let Some(track) = &track {
            self.0.library.remember_tracks(std::slice::from_ref(track));
        }
        self.schedule_persist_session();
    }

    pub fn stop(&self) {
        let mut state = self.lock();
        if state.phase != ImportPhase::Running {
            return;
        }
        state.stop_requested = true;
        state.phase = ImportPhase::Stopping;
        if let Some(cancel) = &state.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        self.publish_state_with(&state);
    }

    pub fn discard(&self) {
        let owner = {
            let mut state = self.lock();
            state.run += 1;
            if let Some(timer) = state.persist_timer.take() {
                timer.abort();
            }
            if let Some(cancel) = state.cancel.take() {
                cancel.store(true, Ordering::Relaxed);
            }
            state.reset_run();
            self.remove_chunks(&mut state);
            self.publish_state_with(&state);
            state.owner.clone()
        };
        self.clear_session(&owner);
    }

    pub fn forget_history(&self, id: &str) {
        let state = self.lock();
        let changed = self
            .0
            .doc
            .update(|stored| stored.remove_history(&state.owner, id));
        if changed {
            self.publish_history_with(&state);
        }
    }

    pub fn rerun_history(&self, id: &str) {
        let state = self.lock();
        let request = self.0.doc.read(|stored| {
            stored
                .history
                .iter()
                .find(|item| item.owner == state.owner && item.entry.id == id)
                .and_then(|item| item.entry.request.clone())
        });
        if let Some(request) = request {
            self.launch(state, request);
        }
    }

    pub async fn ym_library(&self, token: Option<String>) -> Result<YmLibrary, RpcError> {
        let (epoch, remembered) = {
            let state = self.lock();
            (state.epoch, state.session_ym_token.clone())
        };
        let stored = match remembered {
            Some(token) => Some(token),
            None => self.vault_token().await,
        };
        let resolved = token
            .as_deref()
            .map(clean_token)
            .filter(|t| !t.is_empty())
            .or(stored)
            .ok_or_else(|| RpcError::new("ym_token_invalid", "missing yandex music token"))?;
        let cancel = AtomicBool::new(false);
        let lib = Ym {
            net: &self.0.net,
            base: &self.0.endpoints.yandex,
            retry_pause: self.0.timing.ym_retry_pause,
            token: Some(&resolved),
            cancel: &cancel,
        }
        .library()
        .await
        .map_err(|failure| {
            tracing::warn!(code = ?failure.code, detail = %failure.detail, "[Import] ym library failed");
            RpcError::new(code_str(failure.code), failure.detail)
        })?;
        let mut state = self.lock();
        if state.epoch == epoch {
            state.session_ym_token = Some(resolved);
        }
        Ok(lib)
    }

    pub async fn find_tracks(&self, query: &str) -> Result<Vec<Track>, RpcError> {
        let found = find_tracks(&self.0.api, query)
            .await
            .map_err(|failure| RpcError::new(code_str(failure.code), failure.detail))?;
        if !found.is_empty() {
            self.0.library.remember_tracks(&found);
        }
        Ok(found)
    }

    pub async fn pick_list_file(
        &self,
        text: PickText,
    ) -> Result<Option<ImportFilePreview>, RpcError> {
        let lang = self.lang();
        let spec = OpenSpec {
            kind: PickKind::File,
            title: Some(text.title.unwrap_or_else(|| pick_list_title(lang))),
            filter: Some(FileFilter::new(
                Some(text.label.unwrap_or_else(|| list_files_label(lang))),
                &["txt", "csv", "tsv"],
            )),
            directory: None,
        };
        let paths = self.0.picker.open(spec).await?;
        let Some(path) = paths.into_iter().next() else {
            return Ok(None);
        };
        match self.read_list_path(&path).await {
            Ok(loaded) => Ok(Some(loaded)),
            Err(code) => {
                self.0.notice.emit(&ImportNotice::ListFileError { code });
                Err(RpcError::new(code_str(code), "bad list file"))
            }
        }
    }

    pub async fn read_list_path(
        &self,
        path: &Path,
    ) -> Result<ImportFilePreview, ImportFailureCode> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        if !matches!(ext.as_deref(), Some("txt" | "csv" | "tsv")) {
            return Err(ImportFailureCode::BadFile);
        }
        let meta = tokio::fs::metadata(path)
            .await
            .map_err(|_| ImportFailureCode::BadFile)?;
        if meta.len() > MAX_LIST_FILE_BYTES {
            return Err(ImportFailureCode::BadFile);
        }
        let bytes = tokio::fs::read(path)
            .await
            .map_err(|_| ImportFailureCode::BadFile)?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let info = preview(&text);
        Ok(ImportFilePreview {
            text,
            preview: info,
        })
    }

    pub async fn retry_pending(&self) -> bool {
        let targets: Vec<String> = {
            let state = self.lock();
            state
                .result
                .as_ref()
                .map(|res| {
                    res.pending_creates
                        .iter()
                        .filter(|c| c.state == sc_library::CreateState::Failed)
                        .filter_map(|c| c.target_urn.clone())
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut ok = false;
        for target in targets {
            if self.0.library.sync_retry(Some(target)).await {
                ok = true;
            }
        }
        ok
    }

    pub async fn flush(&self) -> Result<(), StoreError> {
        self.persist_session_now();
        self.0.doc.flush().await?;
        self.0.session_doc.flush().await
    }
}
