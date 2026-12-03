use std::sync::Arc;

use sc_app::{Change, Store as AppStore};
use sc_library::{SYNC_KEY as LIBRARY_SYNC_KEY, SyncStatus};
use tokio::sync::broadcast::error::RecvError;

use crate::engine::Import;
use crate::save::pending_state_of;
use crate::types::{ImportPendingCreate, ImportPhase};

const SYNC_STATUS_CACHE_MS: u64 = 30_000;

impl Import {
    pub(crate) fn watch_library_sync(&self, app_store: &AppStore) {
        let mut changes = app_store.bus().subscribe();
        let weak = Arc::downgrade(&self.0);
        let handle = self
            .0
            .runtime
            .spawn(async move {
                loop {
                    match changes.recv().await {
                        Ok(Change::Slice(slice)) if &*slice.key == LIBRARY_SYNC_KEY => {
                            let Some(inner) = weak.upgrade() else {
                                return;
                            };
                            let import = Import(inner);
                            if let Some(status) = import.0.library.sync_view().status {
                                import.apply_library_sync(&status);
                            }
                        }
                        Ok(_) => {}
                        Err(RecvError::Lagged(_)) => {
                            let Some(inner) = weak.upgrade() else {
                                return;
                            };
                            let import = Import(inner);
                            if let Some(status) = import.0.library.sync_view().status {
                                import.apply_library_sync(&status);
                            }
                        }
                        Err(RecvError::Closed) => return,
                    }
                }
            })
            .abort_handle();
        self.track_task(handle);
    }

    fn apply_library_sync(&self, status: &SyncStatus) {
        let now = self.0.clock.now_ms();
        let changed = {
            let mut state = self.lock();
            if state.phase != ImportPhase::Done {
                return;
            }
            let Some(result) = state.result.as_mut() else {
                return;
            };
            if result.pending_creates.is_empty() {
                return;
            }
            let server_creates = if status.playlist_creates_truncated {
                None
            } else {
                status.playlist_creates.as_deref()
            };
            let sees_save = now.saturating_sub(result.saved_at) > SYNC_STATUS_CACHE_MS;
            let next_creates: Vec<ImportPendingCreate> = match server_creates {
                Some(list) => result
                    .pending_creates
                    .iter()
                    .filter_map(|create| {
                        if let Some(row) = list.iter().find(|r| r.title == create.title) {
                            Some(ImportPendingCreate {
                                title: create.title.clone(),
                                target_urn: Some(row.target_urn.clone()),
                                state: row.state,
                            })
                        } else if sees_save {
                            None
                        } else {
                            Some(create.clone())
                        }
                    })
                    .collect(),
                None => result.pending_creates.clone(),
            };
            let next_state = pending_state_of(&next_creates, status.needs_relogin);
            let diff = next_creates != result.pending_creates || next_state != result.pending_state;
            if diff {
                result.pending_creates = next_creates;
                result.pending_state = next_state;
            }
            diff
        };
        if changed {
            self.publish_state();
        }
    }
}
