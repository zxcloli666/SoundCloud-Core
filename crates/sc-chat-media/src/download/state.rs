use std::collections::HashMap;
use std::sync::Mutex;

use sc_chat::ConvId;
use serde::Serialize;
use tokio::sync::broadcast;
use uuid::Uuid;

use super::Part;

const CHANGES: usize = 256;
const ROWS_MAX: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum MediaPhase {
    Loading,
    Ready,
    Failed,
    Deleted,
    Lost,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct MediaStatus {
    pub conversation_id: ConvId,
    pub media_id: Uuid,
    pub phase: MediaPhase,
    pub full_phase: Option<MediaPhase>,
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

    pub fn list(&self) -> Vec<MediaStatus> {
        self.rows
            .lock()
            .map(|rows| rows.values().cloned().collect())
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        if let Ok(mut rows) = self.rows.lock() {
            rows.clear();
        }
    }

    pub(super) fn set_part(
        &self,
        conversation_id: ConvId,
        media_id: Uuid,
        part: Part,
        phase: MediaPhase,
        retry_in_ms: Option<u64>,
    ) {
        let next = match self.rows.lock() {
            Ok(mut rows) => {
                if rows.len() >= ROWS_MAX && !rows.contains_key(&media_id) {
                    rows.clear();
                }
                let prev = rows.get(&media_id).cloned();
                let mut status = prev.clone().unwrap_or(MediaStatus {
                    conversation_id,
                    media_id,
                    phase: MediaPhase::Loading,
                    full_phase: None,
                    retry_in_ms: None,
                });
                status.conversation_id = conversation_id;
                match phase {
                    MediaPhase::Deleted | MediaPhase::Lost => {
                        status.phase = phase;
                        status.full_phase = Some(phase);
                        status.retry_in_ms = retry_in_ms;
                    }
                    other => {
                        status.retry_in_ms = None;
                        if part == Part::Image {
                            if !(status.full_phase == Some(MediaPhase::Ready)
                                && other == MediaPhase::Loading)
                            {
                                status.full_phase = Some(other);
                            }
                            if other == MediaPhase::Ready || status.phase != MediaPhase::Ready {
                                status.phase = other;
                            }
                        } else if !(status.phase == MediaPhase::Ready
                            && other == MediaPhase::Loading)
                        {
                            status.phase = other;
                        }
                    }
                }
                if prev.as_ref() != Some(&status) {
                    rows.insert(media_id, status.clone());
                    Some(status)
                } else {
                    None
                }
            }
            Err(_) => None,
        };
        if let Some(status) = next {
            let _ = self.changes.send(status);
        }
    }

    pub(super) fn forget(&self, media_id: Uuid) {
        if let Ok(mut rows) = self.rows.lock() {
            rows.remove(&media_id);
        }
    }
}
