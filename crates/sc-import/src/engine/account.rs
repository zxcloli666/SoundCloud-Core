use std::sync::Arc;
use std::sync::atomic::Ordering;

use sc_app::{Change, Store as AppStore};
use tokio::sync::broadcast::error::RecvError;

use super::Import;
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

    pub(crate) fn watch_account(&self, app_store: AppStore) {
        let mut changes = app_store.bus().subscribe();
        let weak = Arc::downgrade(&self.0);
        self.0.runtime.spawn(async move {
            loop {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let import = Import(inner);
                import.follow_account(import.account_owner()).await;
                loop {
                    match changes.recv().await {
                        Ok(Change::Slice(slice)) if &*slice.key == sc_auth::SLICE_KEY => break,
                        Ok(_) => {}
                        Err(RecvError::Lagged(_)) => break,
                        Err(RecvError::Closed) => return,
                    }
                }
            }
        });
    }

    pub(crate) async fn follow_account(&self, owner: String) {
        if self.lock().owner == owner {
            return;
        }
        let mut token = None;
        if !owner.is_empty() {
            self.adopt_legacy(&owner).await;
            token = self.load_token(owner.clone()).await;
            if self.account_owner() != owner {
                return;
            }
        }
        let epoch = {
            let mut state = self.lock();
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
            self.remove_chunks(&mut state);
            state.reset_run();
            state.last_request = None;
            state.session_ym_token = None;
            state.sync_running = None;
            state.sync_enabling = None;
            state.ym_connected = token.is_some();
            state.owner = owner.clone();
            self.publish_state_with(&state);
            self.publish_history_with(&state);
            self.publish_sync_with(&state);
            state.epoch
        };
        if !owner.is_empty() {
            self.restore_session(epoch);
        }
    }

    async fn adopt_legacy(&self, owner: &str) {
        if !self.0.doc.update(|stored| stored.adopt_legacy(owner)) {
            return;
        }
        self.0.session_doc.update(|doc| doc.adopt(owner));
        let vault = self.0.vault.clone();
        let account = owner.to_string();
        let moved = tokio::task::spawn_blocking(move || {
            if vault.load(&account)?.is_some() {
                return Ok(());
            }
            let Some(token) = vault.load(LEGACY_ACCOUNT)? else {
                return Ok(());
            };
            vault.save(&account, &token)?;
            vault.clear(LEGACY_ACCOUNT)
        })
        .await;
        match moved {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!("[Import] moving the legacy token failed: {error}"),
            Err(error) => tracing::warn!("[Import] moving the legacy token stopped: {error}"),
        }
    }
}
