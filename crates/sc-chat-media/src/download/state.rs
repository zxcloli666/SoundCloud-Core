use std::collections::HashMap;
use std::sync::Mutex;

use sc_chat::ConvId;
use serde::Serialize;
use tokio::sync::broadcast;
use uuid::Uuid;

const CHANGES: usize = 256;
const ROWS_MAX: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum MediaPhase {
    Loading,
    Ready,
    Deleted,
    Lost,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MediaStatus {
    pub conversation_id: ConvId,
    pub media_id: Uuid,
    pub phase: MediaPhase,
    pub retry_in_ms: Option<u64>,
}

pub struct DownloadStates {
    rows: Mutex<HashMap<Uuid, MediaStatus>>,
    changes: broadcast::Sender<MediaStatus>,
}

impl Default for DownloadStates {
    fn default() -> Self {
        Self {
            rows: Mutex::new(HashMap::new()),
            changes: broadcast::channel(CHANGES).0,
        }
    }
}

impl DownloadStates {
    pub fn subscribe(&self) -> broadcast::Receiver<MediaStatus> {
        self.changes.subscribe()
    }

    pub fn get(&self, media_id: Uuid) -> Option<MediaStatus> {
        self.rows.lock().ok()?.get(&media_id).cloned()
    }

    pub fn clear(&self) {
        if let Ok(mut rows) = self.rows.lock() {
            rows.clear();
        }
    }

    pub(super) fn set(&self, status: MediaStatus) {
        let changed = match self.rows.lock() {
            Ok(mut rows) => {
                if rows.len() >= ROWS_MAX && !rows.contains_key(&status.media_id) {
                    rows.clear();
                }
                rows.insert(status.media_id, status.clone()).as_ref() != Some(&status)
            }
            Err(_) => false,
        };
        if changed {
            let _ = self.changes.send(status);
        }
    }

    pub(super) fn forget(&self, media_id: Uuid) {
        if let Ok(mut rows) = self.rows.lock() {
            rows.remove(&media_id);
        }
    }
}
