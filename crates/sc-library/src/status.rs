use std::collections::HashSet;
use std::sync::{Arc, Weak};
use std::time::Duration;

use sc_api::Call;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Notify;
use tokio::task::AbortHandle;
use ts_rs::TS;

use crate::LibraryNotice;
use crate::keys::ListKey;
use crate::library::{Inner, Library};

pub const SYNC_KEY: &str = "library.sync";

const RETRY_COOLDOWN: Duration = Duration::from_secs(2 * 60);
const SYNCED_WRITES: [&str; 5] = ["likes", "me/followings", "playlists", "tracks", "reposts"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum SyncActionKind {
    Likes,
    Follows,
    Playlists,
    Tracks,
    Comments,
    Reactions,
    #[default]
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", default)]
#[ts(optional_fields = nullable)]
pub struct SyncActionBucket {
    pub kind: SyncActionKind,
    #[serde(alias = "pendingCount")]
    pub pending_count: u32,
    #[serde(alias = "delayedCount")]
    pub delayed_count: u32,
    #[serde(alias = "failedCount")]
    pub failed_count: u32,
    #[serde(alias = "deadCount")]
    pub dead_count: u32,
    #[serde(alias = "retryInSec")]
    pub retry_in_sec: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", default)]
#[ts(optional_fields = nullable)]
pub struct SyncStatus {
    #[serde(alias = "pendingCount")]
    pub pending_count: u32,
    #[serde(alias = "failedCount")]
    pub failed_count: u32,
    #[serde(alias = "delayedCount")]
    pub delayed_count: u32,
    #[serde(alias = "retryInSec")]
    pub retry_in_sec: Option<u32>,
    #[serde(alias = "deadCount")]
    pub dead_count: u32,
    #[serde(alias = "needsRelogin")]
    pub needs_relogin: bool,
    pub actions: Vec<SyncActionBucket>,
    #[serde(alias = "playlistCreates")]
    pub playlist_creates: Option<Vec<PlaylistCreate>>,
    #[serde(alias = "playlistCreatesTruncated")]
    pub playlist_creates_truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct PlaylistCreate {
    #[serde(alias = "targetUrn")]
    pub target_urn: String,
    pub title: String,
    pub state: CreateState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum CreateState {
    Queued,
    Delayed,
    Failed,
    #[serde(other)]
    Other,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum SyncPhase {
    #[default]
    Synced,
    Syncing,
    Delayed,
    Failed,
    Dead,
    Relogin,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct SyncView {
    pub status: Option<SyncStatus>,
    pub phase: SyncPhase,
    pub cooling: bool,
    pub failed_only: u32,
}

#[derive(Default)]
pub(crate) struct StatusState {
    cooling: Option<AbortHandle>,
}

impl Library {
    pub async fn sync_retry(&self, target: Option<String>) -> bool {
        let body = match target {
            Some(target) => json!({ "targetUrn": target }),
            None => json!({}),
        };
        let call = Call::post("/me/sync/retry").json(&body).quiet();
        if let Err(error) = self.0.api.call::<IgnoredAny>(call).await {
            tracing::warn!("[Library] sync retry failed: {error}");
            self.0.notice.emit(&LibraryNotice::SyncRetryFailed);
            return false;
        }
        self.set_cooling(true);
        let timer = self.later(RETRY_COOLDOWN, |library| library.set_cooling(false));
        if let Some(old) = self.status().cooling.replace(timer) {
            old.abort();
        }
        self.0.wake_sync.notify_one();
        true
    }

    pub fn refresh_sync(&self) {
        self.0.wake_sync.notify_one();
    }

    fn apply_sync_status(&self, status: Option<SyncStatus>) {
        let before = self.0.sync.read(|view| {
            view.status
                .as_ref()
                .and_then(|status| status.playlist_creates.clone())
        });
        if created(before.as_deref(), status.as_ref()) {
            self.invalidate(|key| *key == ListKey::MyPlaylists);
        }
        let phase = status.as_ref().map(phase_of).unwrap_or_default();
        let failed_only = status
            .as_ref()
            .map_or(0, |s| s.failed_count.saturating_sub(s.dead_count));
        if self.0.sync.read(|view| {
            view.status != status || view.phase != phase || view.failed_only != failed_only
        }) {
            self.0.sync.update(|view| {
                view.status = status;
                view.phase = phase;
                view.failed_only = failed_only;
            });
        }
    }

    pub(crate) fn note_write(&self, path: &str) {
        let synced = path.strip_prefix('/').is_some_and(|rest| {
            SYNCED_WRITES.iter().any(|root| {
                rest.strip_prefix(root)
                    .is_some_and(|tail| tail.is_empty() || tail.starts_with('/'))
            })
        });
        if synced {
            self.later(self.0.timing.sync_after_write, |library| {
                library.0.wake_sync.notify_one()
            });
        }
        self.bump_action_history();
    }

    pub(crate) fn forget_sync(&self) {
        if let Some(timer) = self.status().cooling.take() {
            timer.abort();
        }
        if self.0.sync.read(|view| *view != SyncView::default()) {
            self.0.sync.set(SyncView::default());
        }
    }

    fn set_cooling(&self, cooling: bool) {
        if self.0.sync.read(|view| view.cooling != cooling) {
            self.0.sync.update(|view| view.cooling = cooling);
        }
    }
}

pub(crate) async fn poll_loop(weak: Weak<Inner>, wake: Arc<Notify>, every: Duration) {
    loop {
        tokio::select! {
            _ = tokio::time::sleep(every) => {}
            _ = wake.notified() => {}
        }
        let Some((generation, api)) = weak.upgrade().and_then(|inner| {
            let library = Library(inner);
            library
                .0
                .auth
                .logged_in()
                .then(|| (library.generation(), library.0.api.clone()))
        }) else {
            if weak.strong_count() == 0 {
                return;
            }
            continue;
        };
        let call = Call::get("/me/sync").silent(&[404]).quiet();
        let status = match api.call::<SyncStatus>(call).await {
            Ok(status) => Some(status),
            Err(error) if error.status() == Some(404) => None,
            Err(error) => {
                tracing::debug!("[Library] sync status failed: {error}");
                continue;
            }
        };
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let library = Library(inner);
        if generation != library.generation() {
            continue;
        }
        library.apply_sync_status(status);
    }
}

fn created(before: Option<&[PlaylistCreate]>, now: Option<&SyncStatus>) -> bool {
    let (Some(before), Some(now)) = (before, now) else {
        return false;
    };
    let Some(creates) = now.playlist_creates.as_ref() else {
        return false;
    };
    if now.playlist_creates_truncated {
        return false;
    }
    let still: HashSet<&str> = creates
        .iter()
        .map(|create| create.target_urn.as_str())
        .collect();
    before
        .iter()
        .any(|create| !still.contains(create.target_urn.as_str()))
}

pub fn phase_of(status: &SyncStatus) -> SyncPhase {
    if status.needs_relogin {
        SyncPhase::Relogin
    } else if status.dead_count > 0 {
        SyncPhase::Dead
    } else if status.delayed_count > 0 {
        SyncPhase::Delayed
    } else if status.failed_count > status.dead_count {
        SyncPhase::Failed
    } else if status.pending_count > 0 {
        SyncPhase::Syncing
    } else {
        SyncPhase::Synced
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_phase_follows_the_worst_count() {
        let status = |pending, failed, delayed, dead, relogin| SyncStatus {
            pending_count: pending,
            failed_count: failed,
            delayed_count: delayed,
            dead_count: dead,
            needs_relogin: relogin,
            ..SyncStatus::default()
        };
        assert_eq!(phase_of(&status(0, 0, 0, 0, false)), SyncPhase::Synced);
        assert_eq!(phase_of(&status(3, 0, 0, 0, false)), SyncPhase::Syncing);
        assert_eq!(phase_of(&status(3, 2, 0, 0, false)), SyncPhase::Failed);
        assert_eq!(phase_of(&status(3, 2, 0, 2, false)), SyncPhase::Dead);
        assert_eq!(phase_of(&status(3, 2, 1, 0, false)), SyncPhase::Delayed);
        assert_eq!(phase_of(&status(0, 0, 0, 0, true)), SyncPhase::Relogin);
    }

    #[test]
    fn a_finished_playlist_create_refreshes_my_playlists() {
        let create = |urn: &str| PlaylistCreate {
            target_urn: urn.to_string(),
            title: "t".to_string(),
            state: CreateState::Queued,
        };
        let now = |creates: Vec<PlaylistCreate>, truncated| SyncStatus {
            playlist_creates: Some(creates),
            playlist_creates_truncated: truncated,
            ..SyncStatus::default()
        };
        let before = [create("a"), create("b")];
        assert!(created(Some(&before), Some(&now(vec![create("a")], false))));
        assert!(!created(Some(&before), Some(&now(vec![create("a")], true))));
        assert!(!created(Some(&before), Some(&now(before.to_vec(), false))));
        assert!(!created(None, Some(&now(vec![], false))));
    }
}
