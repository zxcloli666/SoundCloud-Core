use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::engine::Import;
use crate::failure::ImportFailureCode;
use crate::stored::StoredSyncEntry;
use crate::sync_append::{AppendCtx, append};
use crate::sync_plan::{backoff_ms, uses_ym};
use crate::sync_run::{PullCtx, PullOutput, current_of, pull, title_of};
use crate::sync_types::{ImportNotice, ImportSyncTarget};

struct SyncRun {
    owner: String,
    epoch: u64,
    cancel: Arc<AtomicBool>,
}

impl Import {
    pub(super) async fn baseline_entry(
        &self,
        mut base: StoredSyncEntry,
        token: Option<&str>,
    ) -> Result<StoredSyncEntry, ImportFailureCode> {
        let current = current_of(&self.0.api, &self.0.library, &base.target)
            .await
            .map_err(|failure| failure.code)?;
        let base_title = match &base.target {
            ImportSyncTarget::Playlist { urns } if !urns.is_empty() => {
                title_of(&self.0.api, &urns[0])
                    .await
                    .map_err(|failure| failure.code)?
            }
            _ => base.title.clone(),
        };
        let cancel = AtomicBool::new(false);
        let out = pull(&self.pull_ctx(&cancel), &base, token, &current.urns, true)
            .await
            .map_err(|failure| failure.code)?;
        let now = self.0.clock.now_ms();
        let count = self
            .0
            .doc
            .read(|stored| stored.sync.iter().filter(|e| e.owner == base.owner).count())
            as u64;
        let interval = self.0.timing.sync_interval.as_millis() as u64;
        let stagger_step = self.0.timing.sync_stagger.as_millis() as u64;
        let half = (interval / 2).max(1);
        let stagger = (count.saturating_mul(stagger_step)) % half;
        base.base_title = base_title;
        base.seen = out.seen;
        base.added = if matches!(base.target, ImportSyncTarget::Playlist { .. }) {
            current.urns
        } else {
            Vec::new()
        };
        base.last_at = now;
        base.next_at = now.saturating_add(interval).saturating_add(stagger);
        Ok(base)
    }

    pub(super) async fn run_sync_entry(&self, id: &str) {
        if !self.0.auth.premium() || !self.0.auth.logged_in() {
            return;
        }
        let (entry, run) = {
            let mut state = self.lock();
            if state.owner.is_empty() || state.sync_running.is_some() {
                return;
            }
            let owner = state.owner.clone();
            let entry = self.0.doc.read(|stored| {
                stored
                    .sync
                    .iter()
                    .find(|e| e.owner == owner && e.id == id)
                    .cloned()
            });
            let Some(entry) = entry else {
                return;
            };
            let cancel = Arc::new(AtomicBool::new(false));
            state.sync_running = Some(id.to_string());
            state.sync_cancel = Some(cancel.clone());
            self.publish_sync_with(&state);
            let run = SyncRun {
                owner,
                epoch: state.epoch,
                cancel,
            };
            (entry, run)
        };

        let token = if uses_ym(&entry.request, entry.kind) {
            self.vault_token().await
        } else {
            None
        };
        let outcome = self.execute_sync(&entry, token.as_deref(), &run).await;
        match outcome {
            Ok((out, added_count)) => {
                let now = self.0.clock.now_ms();
                let interval = self.0.timing.sync_interval.as_millis() as u64;
                let applied = self.patch_sync_at(Some(run.epoch), id, |item| {
                    item.seen = out.seen;
                    item.added = out.added;
                    item.latest = out.latest;
                    item.removed = out.removed;
                    item.last_at = now;
                    item.next_at = now.saturating_add(interval);
                    item.fresh = item.fresh.saturating_add(added_count);
                    item.error = None;
                    item.failures = 0;
                });
                if applied && added_count > 0 {
                    self.0.notice.emit(&ImportNotice::SyncAdded {
                        id: entry.id.clone(),
                        title: entry.title.clone(),
                        count: added_count,
                    });
                }
            }
            Err(code) => {
                if code == ImportFailureCode::SessionExpired {
                    self.0.auth.note_gap();
                }
                let now = self.0.clock.now_ms();
                let failures = entry.failures.saturating_add(1);
                let next_at = if code.is_halting() {
                    entry.next_at
                } else {
                    now.saturating_add(backoff_ms(failures, &self.0.timing))
                };
                self.patch_sync_at(Some(run.epoch), id, |item| {
                    item.error = Some(code);
                    item.failures = failures;
                    item.next_at = next_at;
                });
            }
        }
        let mut state = self.lock();
        if state.epoch == run.epoch {
            state.sync_running = None;
            state.sync_cancel = None;
            self.publish_sync_with(&state);
        }
    }

    async fn execute_sync(
        &self,
        entry: &StoredSyncEntry,
        token: Option<&str>,
        run: &SyncRun,
    ) -> Result<(PullOutput, usize), ImportFailureCode> {
        let alive = || self.lock().epoch == run.epoch;
        let current = current_of(&self.0.api, &self.0.library, &entry.target)
            .await
            .map_err(|failure| failure.code)?;
        let out = pull(
            &self.pull_ctx(&run.cancel),
            entry,
            token,
            &current.urns,
            false,
        )
        .await
        .map_err(|failure| failure.code)?;
        if !alive() {
            return Err(ImportFailureCode::SourceUnavailable);
        }
        let entry_id = entry.id.clone();
        let added_count = out.to_add.len();
        let ctx = AppendCtx {
            api: &self.0.api,
            library: &self.0.library,
            doc: &self.0.doc,
            clock: &*self.0.clock,
            timing: &self.0.timing,
            owner: &run.owner,
            alive: &alive,
        };
        append(&ctx, entry, &current, &out.to_add, &|urn| {
            self.patch_sync_at(Some(run.epoch), &entry_id, |item| {
                if let ImportSyncTarget::Playlist { urns } = &mut item.target
                    && !urns.contains(&urn)
                {
                    urns.push(urn);
                }
            });
        })
        .await
        .map_err(|failure| failure.code)?;
        Ok((out, added_count))
    }

    fn pull_ctx<'a>(&'a self, cancel: &'a AtomicBool) -> PullCtx<'a> {
        PullCtx {
            net: &self.0.net,
            api: &self.0.api,
            endpoints: &self.0.endpoints,
            timing: &self.0.timing,
            cancel,
        }
    }

    pub(super) fn patch_sync(&self, id: &str, change: impl FnOnce(&mut StoredSyncEntry)) {
        self.patch_sync_at(None, id, change);
    }

    pub(super) fn patch_sync_at(
        &self,
        epoch: Option<u64>,
        id: &str,
        change: impl FnOnce(&mut StoredSyncEntry),
    ) -> bool {
        let state = self.lock();
        if epoch.is_some_and(|epoch| epoch != state.epoch) {
            return false;
        }
        let changed = self.0.doc.update(|stored| {
            let Some(entry) = stored
                .sync
                .iter_mut()
                .find(|e| e.owner == state.owner && e.id == id)
            else {
                return false;
            };
            let before = entry.clone();
            change(entry);
            *entry != before
        });
        if changed {
            self.publish_sync_with(&state);
        }
        true
    }

    pub(super) async fn drop_token_if_unused(&self) {
        let used = {
            let state = self.lock();
            self.0.doc.read(|stored| {
                stored.sync.iter().any(|entry| {
                    entry.owner == state.owner
                        && entry.enabled
                        && uses_ym(&entry.request, entry.kind)
                })
            })
        };
        if !used && self.lock().ym_connected {
            self.clear_vault_token().await;
        }
    }
}
