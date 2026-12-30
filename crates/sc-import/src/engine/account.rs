use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use sc_app::{Change, Store as AppStore};
use tokio::sync::broadcast::error::RecvError;

use super::{Import, Inner};
use crate::config::LEGACY_ACCOUNT;

impl Import {
    pub fn account(&self) -> String {
        self.lock().owner.clone()
    }

    pub(crate) fn account_owner(&self) -> String {
        self.0
            .auth
            .session()
            .user
            .map(|user| user.user.urn)
            .unwrap_or_default()
    }

    pub(crate) fn watch_account(&self, app_store: &AppStore) {
        let mut changes = app_store.bus().subscribe();
        let weak = Arc::downgrade(&self.0);
        let handle = self
            .0
            .runtime
            .spawn(async move {
                loop {
                    let owner = {
                        let Some(inner) = weak.upgrade() else {
                            return;
                        };
                        Import(inner).account_owner()
                    };
                    Self::follow_account_weak(&weak, owner).await;
                    loop {
                        match changes.recv().await {
                            Ok(Change::Slice(slice)) if &*slice.key == sc_auth::SLICE_KEY => break,
                            Ok(_) => {}
                            Err(RecvError::Lagged(_)) => break,
                            Err(RecvError::Closed) => return,
                        }
                    }
                }
            })
            .abort_handle();
        self.track_task(handle);
    }

    pub(crate) async fn follow_account_weak(weak: &Weak<Inner>, owner: String) {
        let prep = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let import = Import(inner);
            if import.lock().owner == owner {
                return;
            }
            if owner.is_empty() {
                None
            } else {
                let adopted = import.0.doc.update(|stored| stored.adopt_legacy(&owner));
                if adopted {
                    import.0.session_doc.update(|doc| doc.adopt(&owner));
                }
                Some((adopted, import.0.vault.clone()))
            }
        };
        let mut token = None;
        if let Some((adopted, vault)) = prep {
            if adopted {
                let move_vault = vault.clone();
                let account = owner.clone();
                let moved = tokio::task::spawn_blocking(move || {
                    if move_vault.load(&account)?.is_some() {
                        return Ok(());
                    }
                    let Some(legacy_token) = move_vault.load(LEGACY_ACCOUNT)? else {
                        return Ok(());
                    };
                    move_vault.save(&account, &legacy_token)?;
                    move_vault.clear(LEGACY_ACCOUNT)
                })
                .await;
                match moved {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => {
                        tracing::warn!("[Import] moving the legacy token failed: {error}");
                    }
                    Err(error) => {
                        tracing::warn!("[Import] moving the legacy token stopped: {error}");
                    }
                }
            }
            if weak.strong_count() == 0 {
                return;
            }
            let account = owner.clone();
            token = match tokio::task::spawn_blocking(move || vault.load(&account)).await {
                Ok(Ok(value)) => value,
                Ok(Err(error)) => {
                    tracing::warn!("[Import] reading token from vault failed: {error}");
                    None
                }
                Err(error) => {
                    tracing::warn!("[Import] vault task stopped: {error}");
                    None
                }
            };
        }
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let import = Import(inner);
        if !owner.is_empty() && import.account_owner() != owner {
            return;
        }
        let epoch = {
            let mut state = import.lock();
            if state.owner == owner {
                return;
            }
            state.epoch += 1;
            state.run += 1;
            if let Some(cancel) = state.cancel.take() {
                cancel.store(true, Ordering::Relaxed);
            }
            if let Some(cancel) = state.sync_cancel.take() {
                cancel.store(true, Ordering::Relaxed);
            }
            if let Some(timer) = state.persist_timer.take() {
                timer.abort();
            }
            import.remove_chunks(&mut state);
            state.reset_run();
            state.last_request = None;
            state.session_ym_token = None;
            state.session_spotify_token = None;
            state.session_vk_token = None;
            state.sync_running = None;
            state.sync_enabling = None;
            state.ym_connected = token.is_some();
            state.owner = owner.clone();
            import.publish_state_with(&state);
            import.publish_history_with(&state);
            import.publish_sync_with(&state);
            state.epoch
        };
        if !owner.is_empty() {
            import.restore_session(epoch);
        }
    }
}
