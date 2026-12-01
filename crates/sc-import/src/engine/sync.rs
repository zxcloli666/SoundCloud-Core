use crate::engine::Import;
use crate::failure::ImportFailureCode;
use crate::source::ym::clean_token;
use crate::stored::StoredSyncEntry;
use crate::sync_plan::{clamp_next_at, needs_token, next_due, uses_ym};

impl Import {
    pub async fn sync_enable(
        &self,
        history_id: &str,
        given_token: Option<String>,
    ) -> Option<ImportFailureCode> {
        if !self.0.auth.logged_in() {
            return Some(ImportFailureCode::SessionExpired);
        }
        if !self.sync_allowed() {
            return Some(ImportFailureCode::PremiumRequired);
        }
        let (owner, epoch, remembered) = {
            let state = self.lock();
            (
                state.owner.clone(),
                state.epoch,
                state.session_ym_token.clone(),
            )
        };
        if owner.is_empty() {
            return Some(ImportFailureCode::SessionExpired);
        }
        let history = self.0.doc.read(|stored| {
            stored
                .history
                .iter()
                .find(|item| item.owner == owner && item.entry.id == history_id)
                .map(|item| item.entry.clone())
        })?;
        let source = history.sync.clone()?;
        let given = given_token
            .as_deref()
            .map(clean_token)
            .filter(|t| !t.is_empty());
        let token = match given.or(remembered) {
            Some(token) => Some(token),
            None => self.vault_token().await,
        };
        if needs_token(&source.request) && token.is_none() {
            return Some(ImportFailureCode::YmTokenInvalid);
        }
        let base = StoredSyncEntry {
            owner: owner.clone(),
            id: history.id.clone(),
            title: history.title.clone(),
            kind: history.kind,
            request: source.request.clone(),
            target: source.target.clone(),
            base_title: history.title.clone(),
            enabled: true,
            seen: Vec::new(),
            added: Vec::new(),
            latest: Vec::new(),
            removed: Vec::new(),
            last_at: 0,
            next_at: 0,
            fresh: 0,
            error: None,
            failures: 0,
        };
        let exists = {
            let mut state = self.lock();
            if state.epoch != epoch || state.sync_enabling.is_some() {
                return None;
            }
            let exists = self.0.doc.read(|stored| {
                stored
                    .sync
                    .iter()
                    .any(|entry| entry.owner == owner && entry.id == history.id)
            });
            if !exists {
                state.sync_enabling = Some(history.id.clone());
                self.publish_sync_with(&state);
            }
            exists
        };
        if let Some(token) = &token
            && uses_ym(&base.request, base.kind)
        {
            self.save_vault_token(token).await;
        }
        if exists {
            self.sync_resume(&history.id);
            return None;
        }

        let result = self.baseline_entry(base, token.as_deref()).await;
        let failed = {
            let mut state = self.lock();
            if state.epoch != epoch {
                return None;
            }
            state.sync_enabling = None;
            let failed = match result {
                Ok(entry) => {
                    self.0.doc.update(|stored| {
                        let taken = stored
                            .sync
                            .iter()
                            .any(|old| old.owner == entry.owner && old.id == entry.id);
                        if !taken {
                            stored.sync.push(entry);
                        }
                    });
                    None
                }
                Err(code) => Some(code),
            };
            self.publish_sync_with(&state);
            failed
        };
        if failed.is_some() {
            self.drop_token_if_unused().await;
        }
        failed
    }

    pub async fn sync_disable(&self, id: &str) {
        self.patch_sync(id, |entry| entry.enabled = false);
        self.drop_token_if_unused().await;
    }

    pub fn sync_resume(&self, id: &str) {
        let has_token = self.lock().ym_connected;
        self.patch_sync(id, |entry| {
            entry.enabled = true;
            entry.failures = 0;
            if needs_token(&entry.request) && !has_token {
                entry.error = Some(ImportFailureCode::YmTokenInvalid);
            } else {
                entry.error = None;
            }
        });
    }

    pub async fn sync_now(&self, id: &str) {
        self.run_sync_entry(id).await;
    }

    pub async fn sync_reconnect(&self, id: &str, token: &str) {
        if !self.sync_allowed() {
            return;
        }
        if !self.save_vault_token(token).await {
            return;
        }
        {
            let state = self.lock();
            let changed = self.0.doc.update(|stored| {
                let mut touched = false;
                for entry in &mut stored.sync {
                    if entry.owner == state.owner
                        && entry.error == Some(ImportFailureCode::YmTokenInvalid)
                    {
                        entry.error = None;
                        entry.failures = 0;
                        entry.next_at = 0;
                        touched = true;
                    }
                }
                touched
            });
            if changed {
                self.publish_sync_with(&state);
            }
        }
        self.run_sync_entry(id).await;
    }

    pub async fn sync_disconnect_ym(&self) {
        {
            let state = self.lock();
            self.0.doc.update(|stored| {
                for entry in &mut stored.sync {
                    if entry.owner == state.owner && needs_token(&entry.request) {
                        entry.enabled = false;
                    }
                }
            });
        }
        self.clear_vault_token().await;
    }

    pub fn sync_acknowledge(&self) {
        let state = self.lock();
        let changed = self.0.doc.update(|stored| {
            let mut touched = false;
            for entry in &mut stored.sync {
                if entry.owner == state.owner && entry.fresh > 0 {
                    entry.fresh = 0;
                    touched = true;
                }
            }
            touched
        });
        if changed {
            self.publish_sync_with(&state);
        }
    }

    pub async fn sync_forget(&self, id: &str) {
        let removed = {
            let state = self.lock();
            let removed = self.0.doc.update(|stored| {
                let before = stored.sync.len();
                stored
                    .sync
                    .retain(|entry| entry.owner != state.owner || entry.id != id);
                stored.sync.len() != before
            });
            if removed {
                self.publish_sync_with(&state);
            }
            removed
        };
        if removed {
            self.drop_token_if_unused().await;
        }
    }

    pub async fn sync_tick(&self) {
        if !self.sync_allowed() {
            return;
        }
        let due = {
            let state = self.lock();
            if state.owner.is_empty() || state.sync_running.is_some() || state.is_busy() {
                return;
            }
            let now = self.0.clock.now_ms();
            let interval = self.0.timing.sync_interval.as_millis() as u64;
            let skewed = self.0.doc.read(|stored| {
                stored
                    .sync
                    .iter()
                    .any(|e| e.owner == state.owner && e.next_at > now.saturating_add(interval))
            });
            if skewed {
                self.0
                    .doc
                    .update(|stored| clamp_next_at(&mut stored.sync, &state.owner, now, interval));
                self.publish_sync_with(&state);
            }
            self.0
                .doc
                .read(|stored| next_due(&stored.sync, &state.owner, now))
        };
        if let Some(id) = due {
            self.run_sync_entry(&id).await;
        }
    }
}
