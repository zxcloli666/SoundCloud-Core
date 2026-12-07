use sc_chat::api::wire::MediaSelection;
use sc_chat::{ChatError, Millis};
use sc_rpc::RpcError;
use uuid::Uuid;

use super::ChatStored;
use crate::chat::Chat;
use crate::error::rpc_error;

pub(super) const CHUNK: usize = 500;
const WINDOW_S: u32 = 15;

#[derive(Debug)]
pub(crate) struct Undo {
    pub(crate) ids: Vec<Uuid>,
    pub(crate) items: Vec<ChatStored>,
    pub(crate) count: u32,
    pub(crate) freed: u64,
    pub(crate) all: bool,
    pub(crate) started_at: Millis,
    pub(crate) until: Millis,
    pub(crate) turn: u64,
}

pub(crate) fn undo_window(configured: u32) -> u32 {
    if configured == 0 {
        WINDOW_S
    } else {
        configured
    }
}

impl Chat {
    pub(crate) async fn storage_delete(&self, ids: Vec<Uuid>) -> Result<(), RpcError> {
        self.delete_stored(ids).await.map_err(rpc_error)
    }

    pub async fn delete_stored(&self, ids: Vec<Uuid>) -> Result<(), ChatError> {
        let ids: Vec<Uuid> = match ids.is_empty() {
            true => self.state().shelf.selected.iter().copied().collect(),
            false => ids,
        };
        if ids.is_empty() {
            return Err(ChatError::Invalid);
        }
        {
            let mut state = self.state();
            state.shelf.view.deleting = true;
            state.shelf.view.delete_error = None;
            self.publish_storage(&state);
        }
        let api = self.0.runtime.api().clone();
        let mut deleted_ids = Vec::new();
        let mut freed_total = 0u64;
        let mut usage = None;
        let mut failed = None;
        for chunk in ids.chunks(CHUNK) {
            match api.delete_media(&MediaSelection::ids(chunk.to_vec())).await {
                Ok(answer) => {
                    deleted_ids.extend_from_slice(chunk);
                    freed_total = freed_total.saturating_add(answer.freed);
                    usage = Some((answer.used, answer.quota));
                }
                Err(error) => {
                    failed = Some(error);
                    break;
                }
            }
        }
        {
            let mut state = self.state();
            state.shelf.view.deleting = false;
            state.shelf.view.delete_error = failed.clone();
            if deleted_ids.is_empty() {
                self.publish_storage(&state);
            }
        }
        if !deleted_ids.is_empty() {
            let count = deleted_ids.len() as u32;
            self.hold_deleted(deleted_ids, count, freed_total, false, usage);
        }
        failed.map_or(Ok(()), Err)
    }

    pub(crate) async fn storage_delete_all(&self) -> Result<(), RpcError> {
        self.delete_all_stored().await.map_err(rpc_error)
    }

    pub async fn delete_all_stored(&self) -> Result<(), ChatError> {
        {
            let mut state = self.state();
            state.shelf.view.deleting = true;
            state.shelf.view.delete_error = None;
            self.publish_storage(&state);
        }
        let answer = self
            .0
            .runtime
            .api()
            .delete_media(&MediaSelection::all())
            .await;
        match answer {
            Ok(answer) => {
                let ids: Vec<Uuid> = {
                    let mut state = self.state();
                    state.shelf.view.deleting = false;
                    state.shelf.view.delete_error = None;
                    state.shelf.view.items.iter().map(|item| item.id).collect()
                };
                if answer.deleted > 0 {
                    self.hold_deleted(
                        ids,
                        answer.deleted,
                        answer.freed,
                        true,
                        Some((answer.used, answer.quota)),
                    );
                } else {
                    let mut state = self.state();
                    state.shelf.selected.clear();
                    state.shelf.view.used = answer.used;
                    state.shelf.view.quota = answer.quota;
                    self.sync_config_meter(answer.used, answer.quota);
                    self.publish_storage(&state);
                }
                Ok(())
            }
            Err(error) => {
                let mut state = self.state();
                state.shelf.view.deleting = false;
                state.shelf.view.delete_error = Some(error.clone());
                self.publish_storage(&state);
                Err(error)
            }
        }
    }

    fn hold_deleted(
        &self,
        ids: Vec<Uuid>,
        count: u32,
        freed: u64,
        all: bool,
        usage: Option<(u64, u64)>,
    ) {
        let now = self.0.clock.now_ms();
        let window = undo_window(
            self.0
                .runtime
                .config()
                .map_or(0, |config| config.media.limits.restore_window_s),
        );
        let (armed, lapsed) = {
            let mut state = self.state();
            state.opened += 1;
            let next = state.opened;
            let shelf = &mut state.shelf;
            let items = if all {
                shelf.turn += 1;
                shelf.cursor = None;
                shelf.selected.clear();
                shelf.view.conv = None;
                shelf.view.more = false;
                shelf.view.items_loaded = true;
                shelf.view.files = 0;
                shelf.view.reserved = 0;
                shelf.view.conversations.clear();
                std::mem::take(&mut shelf.view.items)
            } else {
                let (removed, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut shelf.view.items)
                    .into_iter()
                    .partition(|item| ids.contains(&item.id));
                shelf.view.items = kept;
                for id in &ids {
                    shelf.selected.remove(id);
                }
                deduct_removed(
                    &mut shelf.view.files,
                    &mut shelf.view.conversations,
                    &removed,
                );
                removed
            };
            let inferred_freed = if freed > 0 {
                freed
            } else {
                items.iter().map(|i| i.bytes).sum()
            };
            if let Some((used, quota)) = usage {
                shelf.view.used = used;
                shelf.view.quota = quota;
                self.sync_config_meter(used, quota);
            }
            shelf.view.undo_error = None;
            shelf.view.undo_quota_used = None;
            shelf.view.undo_quota_limit = None;
            shelf.view.undo_outcome = None;
            let held = shelf.undo.take();
            let (undo, lapsed, armed) = match held {
                Some(mut undo) if undo.until > now && !shelf.view.restoring => {
                    for id in ids {
                        if !undo.ids.contains(&id) {
                            undo.ids.push(id);
                        }
                    }
                    undo.items.extend(items);
                    undo.count = undo.count.saturating_add(count);
                    undo.freed = undo.freed.saturating_add(inferred_freed);
                    undo.all = undo.all || all;
                    (undo, None, None)
                }
                held => {
                    let undo = Undo {
                        ids,
                        items,
                        count,
                        freed: inferred_freed,
                        all,
                        started_at: now,
                        until: now + Millis::from(window) * 1_000,
                        turn: next,
                    };
                    let armed = Some((undo.turn, undo.until));
                    (undo, held, armed)
                }
            };
            shelf.undo = Some(undo);
            self.publish_storage(&state);
            (armed, lapsed)
        };
        if let Some(lapsed) = lapsed {
            self.commit_deleted(lapsed.ids);
        }
        if let Some((turn, until)) = armed {
            let weak = self.weak();
            let clock = self.0.clock.clone();
            self.0.handle.spawn(async move {
                clock
                    .sleep(u64::try_from(until - clock.now_ms()).unwrap_or(0))
                    .await;
                if let Some(inner) = weak.upgrade() {
                    Chat(inner).undo_lapsed(turn);
                }
            });
        }
    }

    fn undo_lapsed(&self, turn: u64) {
        let ids = {
            let mut state = self.state();
            let ours = state.shelf.undo.as_ref().is_some_and(|u| u.turn == turn);
            if !ours || state.shelf.view.restoring {
                return;
            }
            let undo = state.shelf.undo.take();
            state.shelf.view.undo_error = None;
            state.shelf.view.undo_quota_used = None;
            state.shelf.view.undo_quota_limit = None;
            self.publish_storage(&state);
            undo.map(|undo| undo.ids).unwrap_or_default()
        };
        self.commit_deleted(ids);
    }

    fn commit_deleted(&self, ids: Vec<Uuid>) {
        if !ids.is_empty() {
            self.mark_pictures_deleted(&ids);
        }
        let media = &self.0.media;
        for id in &ids {
            media.downloads().forget(*id);
        }
        let cache = media.cache().clone();
        self.0.handle.spawn_blocking(move || {
            for id in ids {
                if let Err(error) = cache.forget(id) {
                    tracing::info!(%error, "deleted chat media stayed in the cache");
                }
            }
        });
    }
}

fn deduct_removed(
    files: &mut u32,
    conversations: &mut Vec<super::ChatStorageConv>,
    removed: &[ChatStored],
) {
    for item in removed {
        *files = files.saturating_sub(1);
        if let Some(row) = conversations.iter_mut().find(|c| c.id == item.conv) {
            row.files = row.files.saturating_sub(1);
            row.bytes = row.bytes.saturating_sub(item.bytes);
        }
    }
    conversations.retain(|c| c.files > 0);
    conversations.sort_by_key(|a| std::cmp::Reverse(a.bytes));
}
