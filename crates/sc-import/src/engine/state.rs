use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use tokio::task::AbortHandle;

use crate::failure::ImportFailure;
use crate::matcher::CHUNK_SIZE;
use crate::types::{
    ImportDestination, ImportKind, ImportPhase, ImportPrefill, ImportProgress, ImportRequest,
    ImportResult, ImportRow, ImportStage, ImportState,
};

pub(crate) struct RuntimeState {
    pub owner: String,
    pub epoch: u64,
    pub run: u64,
    pub sync_cancel: Option<Arc<AtomicBool>>,
    pub phase: ImportPhase,
    pub kind: Option<ImportKind>,
    pub title: String,
    pub progress: Option<ImportProgress>,
    pub started_at: u64,
    pub rows: Vec<ImportRow>,
    pub destination: ImportDestination,
    pub save_done: usize,
    pub save_total: usize,
    pub result: Option<ImportResult>,
    pub failure: Option<ImportFailure>,
    pub dialog_open: bool,
    pub prefill: Option<ImportPrefill>,
    pub dropping: bool,
    pub stop_requested: bool,
    pub last_request: Option<ImportRequest>,
    pub session_ym_token: Option<String>,
    pub session_spotify_token: Option<String>,
    pub session_vk_token: Option<String>,
    pub cancel: Option<Arc<AtomicBool>>,
    pub persist_timer: Option<AbortHandle>,
    pub save_task: Option<AbortHandle>,
    pub sync_running: Option<String>,
    pub sync_enabling: Option<String>,
    pub ym_connected: bool,
    pub premium: bool,
    pub published_chunks: usize,
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self {
            owner: String::new(),
            epoch: 0,
            run: 0,
            sync_cancel: None,
            phase: ImportPhase::Idle,
            kind: None,
            title: String::new(),
            progress: None,
            started_at: 0,
            rows: Vec::new(),
            destination: ImportDestination::default(),
            save_done: 0,
            save_total: 0,
            result: None,
            failure: None,
            dialog_open: false,
            prefill: None,
            dropping: false,
            stop_requested: false,
            last_request: None,
            session_ym_token: None,
            session_spotify_token: None,
            session_vk_token: None,
            cancel: None,
            persist_timer: None,
            save_task: None,
            sync_running: None,
            sync_enabling: None,
            ym_connected: false,
            premium: false,
            published_chunks: 0,
        }
    }
}

impl RuntimeState {
    pub fn reset_run(&mut self) {
        self.phase = ImportPhase::Idle;
        self.kind = None;
        self.title.clear();
        self.progress = None;
        self.started_at = 0;
        self.rows.clear();
        self.destination = ImportDestination::default();
        self.save_done = 0;
        self.save_total = 0;
        self.result = None;
        self.failure = None;
        self.prefill = None;
        self.stop_requested = false;
    }

    pub fn stage(&self) -> Option<ImportStage> {
        match self.phase {
            ImportPhase::Running | ImportPhase::Stopping => Some(
                self.progress
                    .as_ref()
                    .map_or(ImportStage::Reading, |p| p.stage),
            ),
            ImportPhase::Review => Some(ImportStage::Review),
            ImportPhase::Saving => Some(ImportStage::Saving),
            ImportPhase::Done => Some(ImportStage::Done),
            ImportPhase::Idle | ImportPhase::Error => None,
        }
    }

    pub fn is_busy(&self) -> bool {
        matches!(
            self.phase,
            ImportPhase::Running | ImportPhase::Stopping | ImportPhase::Saving
        )
    }

    pub fn view(&self) -> ImportState {
        let settled = matches!(
            self.phase,
            ImportPhase::Review | ImportPhase::Saving | ImportPhase::Done
        );
        let matched = self.rows.iter().filter(|row| row.urn.is_some()).count();
        let (found_count, missed_count) = if settled {
            (matched, self.rows.len().saturating_sub(matched))
        } else {
            (
                self.progress.as_ref().map_or(0, |p| p.found),
                self.progress.as_ref().map_or(0, |p| p.not_found),
            )
        };
        let first_matched_urn = self.rows.iter().find_map(|row| row.urn.clone());
        ImportState {
            phase: self.phase,
            stage: self.stage(),
            kind: self.kind,
            title: self.title.clone(),
            progress: self.progress.clone(),
            started_at: self.started_at,
            chunk_count: self.rows.len().div_ceil(CHUNK_SIZE),
            row_count: self.rows.len(),
            found_count,
            missed_count,
            first_matched_urn,
            destination: self.destination.clone(),
            save_done: self.save_done,
            save_total: self.save_total,
            result: self.result.clone(),
            failure: self.failure.clone(),
            dialog_open: self.dialog_open,
            prefill: self.prefill.clone(),
            dropping: self.dropping,
        }
    }

    pub fn missed_positions(&self) -> Vec<usize> {
        self.rows
            .iter()
            .filter(|row| row.urn.is_none())
            .map(|row| row.position)
            .collect()
    }

    pub fn missed_text(&self) -> String {
        self.rows
            .iter()
            .filter(|row| row.urn.is_none())
            .map(|row| {
                let artist = row.artist.trim();
                let title = row.title.trim();
                if artist.is_empty() {
                    title.to_string()
                } else {
                    format!("{artist} - {title}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

const ETA_MIN_ROWS: usize = 20;

pub(crate) fn reading_progress() -> ImportProgress {
    ImportProgress {
        stage: ImportStage::Reading,
        title: String::new(),
        total: 0,
        current: 0,
        found: 0,
        not_found: 0,
        errors: 0,
        partial: false,
        eta_ms: None,
    }
}

pub(crate) fn eta_ms(started_at: u64, now_ms: u64, current: usize, total: usize) -> Option<u64> {
    if started_at == 0 || current < ETA_MIN_ROWS || total <= current {
        return None;
    }
    let elapsed = now_ms.saturating_sub(started_at) as u128;
    let remaining = (total - current) as u128;
    let ms = elapsed.saturating_mul(remaining) / (current as u128);
    Some(u64::try_from(ms).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::eta_ms;

    #[test]
    fn eta_is_none_before_twenty_rows_and_when_done() {
        assert_eq!(eta_ms(1_000, 5_000, 0, 100), None);
        assert_eq!(eta_ms(1_000, 5_000, 19, 100), None);
        assert_eq!(eta_ms(0, 5_000, 20, 100), None);
        assert_eq!(eta_ms(1_000, 5_000, 100, 100), None);
        assert_eq!(eta_ms(1_000, 5_000, 20, 100), Some(16_000));
    }
}
