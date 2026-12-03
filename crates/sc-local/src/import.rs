use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use sc_app::{FileFilter, OpenSpec, PickKind, PickText};
use sc_rpc::RpcError;

use crate::describe::{ScanContext, run_scan};
use crate::fs::path_key;
use crate::local::Local;
use crate::scan::{AUDIO_EXTENSIONS, is_drop_candidate};
use crate::sync::put_slice;
use crate::text::{audio_files_label, import_message};
use crate::types::{LocalImportOutcome, LocalImportResult, LocalScanProgress};

impl Local {
    pub async fn pick_files(&self, text: PickText) -> Result<Option<LocalImportResult>, RpcError> {
        let lang = self.lock().lang;
        let label = text.label.or_else(|| Some(audio_files_label(lang)));
        let spec = OpenSpec {
            kind: PickKind::Files,
            title: text.title,
            filter: Some(FileFilter::new(label, AUDIO_EXTENSIONS)),
            directory: None,
        };
        let paths = self.0.picker.open(spec).await?;
        if paths.is_empty() {
            return Ok(None);
        }
        Ok(self.scan_paths(paths, false).await)
    }

    pub async fn pick_folders(
        &self,
        text: PickText,
    ) -> Result<Option<LocalImportResult>, RpcError> {
        let spec = OpenSpec {
            kind: PickKind::Folders,
            title: text.title,
            filter: None,
            directory: None,
        };
        let paths = self.0.picker.open(spec).await?;
        if paths.is_empty() {
            return Ok(None);
        }
        Ok(self.scan_paths(paths, true).await)
    }

    pub async fn import_paths(&self, paths: Vec<PathBuf>) -> Option<LocalImportResult> {
        if paths.is_empty() {
            return None;
        }
        self.scan_paths(paths, true).await
    }

    pub fn drop_enter(&self, paths: &[PathBuf]) {
        let count = paths.iter().filter(|p| is_drop_candidate(p)).count();
        let next_drag = (count > 0).then_some(count);
        self.edit_import(|import| import.dragging = next_drag);
    }

    pub fn drop_leave(&self) {
        self.edit_import(|import| import.dragging = None);
    }

    pub async fn drop_paths(&self, paths: Vec<PathBuf>) -> Option<LocalImportResult> {
        self.drop_leave();
        let candidates: Vec<PathBuf> = paths.into_iter().filter(|p| is_drop_candidate(p)).collect();
        self.import_paths(candidates).await
    }

    pub async fn rescan(&self) -> Option<LocalImportResult> {
        let Ok(_guard) = self.0.scan_lock.clone().try_lock_owned() else {
            return None;
        };
        let folders: Vec<PathBuf> = {
            let state = self.lock();
            state.stored.folders.iter().map(PathBuf::from).collect()
        };
        let result = if folders.is_empty() {
            None
        } else {
            self.scan_paths_locked(folders, false).await
        };
        self.check_missing_inner().await;
        result
    }

    pub(crate) fn clear_import_result(&self) {
        self.edit_import(|import| import.last = None);
    }

    pub(crate) fn set_scanning(&self, progress: Option<LocalScanProgress>) {
        self.edit_import(|import| import.scanning = progress);
    }

    async fn scan_paths(
        &self,
        roots: Vec<PathBuf>,
        remember_folders: bool,
    ) -> Option<LocalImportResult> {
        let Ok(_guard) = self.0.scan_lock.clone().try_lock_owned() else {
            return None;
        };
        self.scan_paths_locked(roots, remember_folders).await
    }

    async fn scan_paths_locked(
        &self,
        roots: Vec<PathBuf>,
        remember_folders: bool,
    ) -> Option<LocalImportResult> {
        if roots.is_empty() {
            return None;
        }

        let (scan_start_rev, excluded_keys, existing_by_path) = {
            let mut state = self.lock();
            state.import.scanning = Some(LocalScanProgress { done: 0, total: 0 });
            put_slice(&self.0.import, state.import.clone());
            let excluded: HashSet<String> =
                state.stored.excluded.iter().map(|p| path_key(p)).collect();
            let existing: HashMap<String, _> = state
                .stored
                .tracks
                .values()
                .map(|track| (path_key(&track.path), track.clone()))
                .collect();
            (state.rev, excluded, existing)
        };

        let fs = Arc::clone(&self.0.fs);
        let ctx = ScanContext {
            covers_dir: self.0.covers_dir.clone(),
            cover_lock: Arc::clone(&self.0.cover_lock),
            limits: self.0.limits,
            excluded_keys,
            existing_by_path,
            reporter: self.clone(),
        };

        let scanned = self
            .0
            .runtime
            .spawn_blocking(move || run_scan(fs.as_ref(), &roots, &ctx))
            .await;

        let scanned = match scanned {
            Ok(scanned) => scanned,
            Err(error) => {
                tracing::warn!(%error, "[Local] scan task failed");
                let result = self.finish_failed();
                self.0.imported.emit(&result);
                return Some(result);
            }
        };

        let result = self.merge_scanned(scanned, remember_folders, scan_start_rev);
        self.0.imported.emit(&result);
        Some(result)
    }

    fn finish_failed(&self) -> LocalImportResult {
        let mut state = self.lock();
        state.import_seq += 1;
        let result = LocalImportResult {
            seq: state.import_seq,
            outcome: LocalImportOutcome::Failed,
            added_ids: Vec::new(),
            added_urns: Vec::new(),
            skipped: Vec::new(),
            skipped_total: 0,
            failed: Vec::new(),
            failed_total: 0,
            message: import_message(state.lang, LocalImportOutcome::Failed, 0),
        };
        state.import.scanning = None;
        state.import.last = Some(result.clone());
        put_slice(&self.0.import, state.import.clone());
        result
    }
}
