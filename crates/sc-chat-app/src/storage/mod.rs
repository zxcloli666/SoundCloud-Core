mod cache;
mod restore;
mod types;
mod undo;
mod usage;

use std::collections::{BTreeSet, HashSet};

use sc_chat::{ChatError, ConvId, MineOrder, MineQuery};
use sc_chat_media::{KNOWN_MAX, MediaRef, keyed};
use uuid::Uuid;

use crate::chat::{Chat, State};

pub use types::{ChatStorage, ChatStorageConv, ChatStorageOutcome, ChatStored, ChatStoredState};
pub(crate) use types::{Shelf, conv_usage, stored};
pub(crate) use undo::undo_window;

const PAGE: u32 = 100;

impl Chat {
    pub(crate) async fn storage_open(&self, order: MineOrder, conv: Option<ConvId>) {
        let config = self.0.runtime.config();
        let turn = {
            let mut state = self.state();
            let shelf = &mut state.shelf;
            shelf.turn += 1;
            shelf.cursor = None;
            shelf.selected.clear();
            shelf.view.open = true;
            shelf.view.loading = true;
            shelf.view.more_loading = false;
            shelf.view.items_loaded = false;
            shelf.view.order = order;
            shelf.view.conv = conv;
            shelf.view.items.clear();
            shelf.view.more = true;
            shelf.view.error = None;
            shelf.view.items_error = None;
            shelf.view.usage_error = None;
            shelf.view.delete_error = None;
            shelf.view.cache_loading = true;
            shelf.view.cache_error = None;
            shelf.view.cache_freed = None;
            if let Some(cfg) = config {
                shelf.view.star = cfg.media.star;
                shelf.view.restore_window_s = undo_window(cfg.media.limits.restore_window_s);
                if !shelf.view.usage_loaded {
                    shelf.view.used = cfg.media.used;
                    shelf.view.quota = cfg.media.quota;
                }
            }
            let turn = shelf.turn;
            self.publish_storage(&state);
            turn
        };
        let usage = self.0.runtime.api().media_usage();
        let cache = self.0.media.cache().clone();
        let size = async {
            let measured = tokio::task::spawn_blocking(move || cache.size()).await;
            let mut state = self.state();
            if state.shelf.turn == turn {
                state.shelf.view.cache_loading = false;
                match measured {
                    Ok(Ok(bytes)) => {
                        state.shelf.view.cache_bytes = bytes;
                        state.shelf.view.cache_error = None;
                    }
                    _ => {
                        state.shelf.view.cache_error = Some(ChatError::Store);
                    }
                }
                self.publish_storage(&state);
            }
        };
        let (usage, ()) = tokio::join!(usage, size);
        {
            let mut state = self.state();
            let shelf = &mut state.shelf;
            if shelf.turn != turn {
                return;
            }
            match usage {
                Ok(usage) => {
                    let total = usage.bytes.saturating_add(usage.reserved);
                    shelf.view.used = total;
                    shelf.view.reserved = usage.reserved;
                    shelf.view.quota = usage.quota;
                    shelf.view.files = usage.files;
                    shelf.view.conversations =
                        usage.conversations.into_iter().map(conv_usage).collect();
                    shelf
                        .view
                        .conversations
                        .sort_by_key(|a| std::cmp::Reverse(a.bytes));
                    shelf.view.usage_loaded = true;
                    shelf.view.usage_error = None;
                    self.sync_config_meter(total, usage.quota);
                }
                Err(error) => {
                    shelf.view.usage_error = Some(error.clone());
                    shelf.view.error = Some(error);
                }
            }
            shelf.view.loading = false;
            self.publish_storage(&state);
        }
        self.storage_more().await;
    }

    pub(crate) async fn storage_more(&self) {
        let (query, turn, initial) = {
            let mut state = self.state();
            let shelf = &mut state.shelf;
            if !shelf.view.open || shelf.view.loading || shelf.view.more_loading || !shelf.view.more
            {
                return;
            }
            let initial = !shelf.view.items_loaded && shelf.view.items.is_empty();
            if initial {
                shelf.view.loading = true;
            } else {
                shelf.view.more_loading = true;
            }
            let query = MineQuery {
                order: shelf.view.order,
                conversation_id: shelf.view.conv,
                cursor: shelf.cursor.clone(),
                limit: PAGE,
            };
            let turn = shelf.turn;
            self.publish_storage(&state);
            (query, turn, initial)
        };
        let page = self.0.runtime.api().media_mine(&query).await;
        let known = match &page {
            Ok(page) if !page.items.is_empty() => {
                let refs: Vec<MediaRef> = page
                    .items
                    .iter()
                    .map(|item| MediaRef {
                        conversation_id: item.conversation_id,
                        media_id: item.id,
                    })
                    .collect();
                self.0
                    .runtime
                    .blocking(move |core| {
                        let mut found = HashSet::new();
                        for chunk in refs.chunks(KNOWN_MAX) {
                            found.extend(keyed(&core.store, chunk)?);
                        }
                        Ok(found)
                    })
                    .await
                    .unwrap_or_default()
            }
            _ => HashSet::new(),
        };
        let mut guard = self.state();
        let state = &mut *guard;
        if state.shelf.turn != turn {
            return;
        }
        let shelf = &mut state.shelf;
        shelf.view.loading = false;
        shelf.view.more_loading = false;
        match page {
            Ok(page) => {
                let hidden: BTreeSet<Uuid> = shelf
                    .undo
                    .as_ref()
                    .map(|undo| undo.ids.iter().copied().collect())
                    .unwrap_or_default();
                let seen: HashSet<Uuid> = shelf.view.items.iter().map(|i| i.id).collect();
                let hide_all = shelf.undo.as_ref().is_some_and(|undo| undo.all);
                let items: Vec<ChatStored> = if hide_all {
                    Vec::new()
                } else {
                    page.items
                        .into_iter()
                        .filter(|item| !hidden.contains(&item.id) && !seen.contains(&item.id))
                        .map(|item| {
                            let is_known = known.contains(&item.id);
                            stored(item, is_known)
                        })
                        .collect()
                };
                for item in &items {
                    state.media.insert(item.id, item.conv);
                }
                let shelf = &mut state.shelf;
                shelf.view.items.extend(items);
                shelf.view.items_loaded = true;
                shelf.view.more = !hide_all && page.next_cursor.is_some();
                shelf.cursor = page.next_cursor;
                shelf.view.items_error = None;
                if initial && shelf.view.usage_error.is_none() {
                    shelf.view.error = None;
                }
            }
            Err(error) => {
                shelf.view.items_error = Some(error.clone());
                shelf.view.error = Some(error);
            }
        }
        self.publish_storage(state);
    }

    pub(crate) fn storage_close(&self) {
        let mut state = self.state();
        let shelf = &mut state.shelf;
        shelf.turn += 1;
        shelf.cursor = None;
        shelf.selected.clear();
        shelf.view.open = false;
        shelf.view.loading = false;
        shelf.view.more_loading = false;
        shelf.view.items.clear();
        shelf.view.items_loaded = false;
        shelf.view.delete_error = None;
        self.publish_storage(&state);
    }

    pub(crate) fn storage_select(&self, ids: Vec<Uuid>, on: bool) {
        let mut state = self.state();
        let shelf = &mut state.shelf;
        for id in ids {
            let known = shelf.view.items.iter().any(|item| item.id == id);
            match on && known {
                true => shelf.selected.insert(id),
                false => shelf.selected.remove(&id),
            };
        }
        self.publish_storage(&state);
    }

    pub(crate) fn storage_dismiss_outcome(&self) {
        let mut state = self.state();
        if state.shelf.view.undo_outcome.take().is_some() {
            state.shelf.outcome_turn += 1;
            self.publish_storage(&state);
        }
    }

    pub(crate) fn sync_config_meter(&self, used: u64, quota: u64) {
        let slice = &self.0.slices.config;
        let changed = slice.read(|caps| {
            caps.as_ref()
                .is_some_and(|c| c.media.used != used || c.media.quota != quota)
        });
        if changed {
            slice.update(|caps| {
                if let Some(c) = caps.as_mut() {
                    c.media.used = used;
                    c.media.quota = quota;
                }
            });
        }
    }

    pub(crate) fn forget_storage(&self, state: &mut State) {
        state.shelf = Shelf::default();
        self.publish_storage(state);
    }

    pub(crate) fn republish_storage(&self) {
        let state = self.state();
        self.publish_storage(&state);
    }

    pub(crate) fn publish_storage(&self, state: &State) {
        if !self.drawing() {
            return;
        }
        let shelf = &state.shelf;
        let mut view = shelf.view.clone();
        view.selected = shelf.selected.iter().copied().collect();
        view.undo_started_at = shelf.undo.as_ref().map(|undo| undo.started_at);
        view.undo_until = shelf.undo.as_ref().map(|undo| undo.until);
        view.undo_count = shelf.undo.as_ref().map_or(0, |undo| undo.count);
        view.undo_bytes = shelf.undo.as_ref().map_or(0, |undo| undo.freed);
        view.undo_all = shelf.undo.as_ref().is_some_and(|undo| undo.all);
        let slice = &self.0.slices.storage;
        if slice.read(|current| *current != view) {
            slice.set(view);
        }
    }
}
