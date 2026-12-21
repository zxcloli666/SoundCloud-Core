use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use sc_chat::{
    ChatError, ConvId, MediaKind, MediaUploadView, MediaUploadsEvent, Millis, UploadObject,
    UploadState,
};
use serde::Serialize;
use tokio::sync::broadcast;
use uuid::Uuid;

use super::delete_queue::write_atomic;
use super::files::DIR;
use super::put::UNIT;

pub const ERRORS: &str = "errors.json";
const CHANGES: usize = 256;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct UploadStatus {
    pub id: Uuid,
    pub conversation_id: ConvId,
    pub album: Uuid,
    pub position: u32,
    pub kind: MediaKind,
    pub state: UploadState,
    pub progress: f32,
    pub bytes_sent: u64,
    pub bytes_total: u64,
    pub motion: bool,
    pub updated_at: Millis,
    pub error: Option<ChatError>,
    pub preview_key: Uuid,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum UploadChange {
    Set { status: UploadStatus },
    Removed { id: Uuid },
}

pub struct UploadStates {
    path: PathBuf,
    rows: Mutex<HashMap<Uuid, UploadStatus>>,
    errors: Mutex<HashMap<Uuid, ChatError>>,
    changes: broadcast::Sender<UploadChange>,
}

impl UploadStates {
    pub fn open(chat_dir: &std::path::Path) -> Self {
        let path = chat_dir.join(DIR).join(ERRORS);
        let kept = fs::read(&path)
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default();
        Self {
            path,
            rows: Mutex::new(HashMap::new()),
            errors: Mutex::new(kept),
            changes: broadcast::channel(CHANGES).0,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<UploadChange> {
        self.changes.subscribe()
    }

    pub fn list(&self) -> Vec<UploadStatus> {
        let mut rows: Vec<UploadStatus> = self
            .rows
            .lock()
            .map(|rows| rows.values().cloned().collect())
            .unwrap_or_default();
        rows.sort_by_key(|row| row.id);
        rows
    }

    pub fn get(&self, id: Uuid) -> Option<UploadStatus> {
        self.rows.lock().ok()?.get(&id).cloned()
    }

    pub fn apply(&self, event: &MediaUploadsEvent) {
        for view in &event.uploads {
            self.set(view);
        }
        for id in &event.removed {
            self.remove(*id);
        }
    }

    pub fn open_with(&self, views: &[MediaUploadView]) {
        let gone: Vec<Uuid> = self
            .rows
            .lock()
            .map(|rows| {
                rows.keys()
                    .filter(|id| !views.iter().any(|view| view.id == **id))
                    .copied()
                    .collect()
            })
            .unwrap_or_default();
        for id in gone {
            self.remove(id);
        }
        for view in views {
            self.set(view);
        }
    }

    pub fn wipe(&self) {
        let ids: Vec<Uuid> = self
            .rows
            .lock()
            .map(|rows| rows.keys().copied().collect())
            .unwrap_or_default();
        for id in ids {
            self.remove(id);
        }
        if let Ok(mut errors) = self.errors.lock() {
            errors.clear();
            self.save(&errors);
        }
    }

    pub fn failed(&self, id: Uuid, error: &ChatError) {
        self.mark(id, Some(error.clone()));
    }

    pub fn refused(&self, id: Uuid, error: &ChatError) {
        if let Ok(mut errors) = self.errors.lock() {
            errors.insert(id, error.clone());
            self.save(&errors);
        }
        self.mark(id, Some(error.clone()));
    }

    pub fn retried(&self, id: Uuid) {
        self.mark(id, None);
        self.forget(id);
    }

    fn set(&self, view: &MediaUploadView) {
        let error = match view.state {
            UploadState::Uploaded | UploadState::Committed => None,
            _ => self.error_of(view.id),
        };
        let status = status_of(view, error);
        self.put(status);
    }

    fn error_of(&self, id: Uuid) -> Option<ChatError> {
        let shown = self
            .rows
            .lock()
            .ok()
            .and_then(|rows| rows.get(&id)?.error.clone());
        shown.or_else(|| self.errors.lock().ok()?.get(&id).cloned())
    }

    fn mark(&self, id: Uuid, error: Option<ChatError>) {
        let changed = {
            let Ok(mut rows) = self.rows.lock() else {
                return;
            };
            match rows.get_mut(&id) {
                Some(row) if row.error != error => {
                    row.error = error;
                    Some(row.clone())
                }
                _ => None,
            }
        };
        if let Some(status) = changed {
            let _ = self.changes.send(UploadChange::Set { status });
        }
    }

    fn put(&self, status: UploadStatus) {
        let changed = match self.rows.lock() {
            Ok(mut rows) => rows.insert(status.id, status.clone()).as_ref() != Some(&status),
            Err(_) => false,
        };
        if changed {
            let _ = self.changes.send(UploadChange::Set { status });
        }
    }

    fn remove(&self, id: Uuid) {
        let had = self
            .rows
            .lock()
            .is_ok_and(|mut rows| rows.remove(&id).is_some());
        self.forget(id);
        if had {
            let _ = self.changes.send(UploadChange::Removed { id });
        }
    }

    fn forget(&self, id: Uuid) {
        if let Ok(mut errors) = self.errors.lock()
            && errors.remove(&id).is_some()
        {
            self.save(&errors);
        }
    }

    fn save(&self, errors: &HashMap<Uuid, ChatError>) {
        let written = match errors.is_empty() {
            true => match fs::remove_file(&self.path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            },
            false => serde_json::to_vec(errors)
                .map_err(std::io::Error::other)
                .and_then(|raw| write_atomic(&self.path, &raw)),
        };
        if written.is_err() {
            tracing::warn!("could not keep upload errors on disk");
        }
    }
}

fn status_of(view: &MediaUploadView, error: Option<ChatError>) -> UploadStatus {
    let (bytes_sent, bytes_total) = bytes_of(view);
    UploadStatus {
        id: view.id,
        conversation_id: view.conversation_id,
        album: view.album,
        position: view.position,
        kind: view.kind,
        state: view.state,
        progress: progress(view, bytes_sent, bytes_total),
        bytes_sent,
        bytes_total,
        motion: view.motion_bytes > 0,
        updated_at: view.updated_at,
        error,
        preview_key: view.id,
    }
}

fn bytes_of(view: &MediaUploadView) -> (u64, u64) {
    let objects = [
        (UploadObject::Image, view.image_bytes),
        (UploadObject::Thumb, view.thumb_bytes),
        (UploadObject::Motion, view.motion_bytes),
    ];
    let total: u64 = objects.iter().map(|(_, bytes)| bytes).sum();
    if matches!(view.state, UploadState::Uploaded | UploadState::Committed) {
        return (total, total);
    }
    if matches!(view.state, UploadState::Queued | UploadState::Reserved) || total == 0 {
        return (0, total);
    }
    let mut done = 0;
    for (object, bytes) in objects {
        if object == view.object {
            done += (u64::from(view.parts_sent) * UNIT).min(bytes);
            break;
        }
        done += bytes;
    }
    (done.min(total), total)
}

fn progress(view: &MediaUploadView, done: u64, total: u64) -> f32 {
    if matches!(view.state, UploadState::Uploaded | UploadState::Committed) {
        return 1.0;
    }
    if matches!(view.state, UploadState::Queued | UploadState::Reserved) || total == 0 {
        return 0.0;
    }
    (done as f32 / total as f32).min(0.99)
}
