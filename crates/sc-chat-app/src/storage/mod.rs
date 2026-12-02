mod undo;

use std::collections::{BTreeSet, HashSet};

use sc_chat::api::wire::{MyMedia, MyMediaStatus};
use sc_chat::{ChatError, ConvId, MediaKind, Millis, MineOrder, MineQuery};
use sc_chat_media::{KNOWN_MAX, MediaRef, keyed};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::chat::{Chat, State};
use crate::conv::media_src;

pub(crate) use undo::{Undo, undo_window};

const PAGE: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatStoredState {
    Uploaded,
    Attached,
    Lost,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatStored {
    pub id: Uuid,
    pub kind: MediaKind,
    pub conv: ConvId,
    pub thumb: String,
    pub bytes: u64,
    pub state: ChatStoredState,
    pub chats: u32,
    pub at: Millis,
    pub known: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatStorage {
    pub open: bool,
    pub loading: bool,
    pub used: u64,
    pub quota: u64,
    pub files: u32,
    pub order: MineOrder,
    pub conv: Option<ConvId>,
    pub items: Vec<ChatStored>,
    pub more: bool,
    pub selected: Vec<Uuid>,
    pub undo_until: Option<Millis>,
    pub undo_count: u32,
    pub cache_bytes: u64,
    pub error: Option<ChatError>,
}

#[derive(Debug, Default)]
pub(crate) struct Shelf {
    pub(crate) view: ChatStorage,
    pub(crate) cursor: Option<String>,
    pub(crate) selected: BTreeSet<Uuid>,
    pub(crate) undo: Option<Undo>,
    pub(crate) turn: u64,
}

fn stored(item: MyMedia, known: bool) -> ChatStored {
    let variant = match item.kind {
        MediaKind::Image => "thumb",
        _ => "image",
    };
    ChatStored {
        id: item.id,
        kind: item.kind,
        conv: item.conversation_id,
        thumb: media_src(item.id, variant),
        bytes: item.bytes,
        state: match item.status {
            MyMediaStatus::Uploaded => ChatStoredState::Uploaded,
            MyMediaStatus::Attached => ChatStoredState::Attached,
            MyMediaStatus::Lost => ChatStoredState::Lost,
        },
        chats: item.chats,
        at: item.created_at,
        known,
    }
}

impl Chat {
    pub(crate) async fn storage_open(&self, order: MineOrder, conv: Option<ConvId>) {
        let turn = {
            let mut state = self.state();
            let shelf = &mut state.shelf;
            shelf.turn += 1;
            shelf.cursor = None;
            shelf.selected.clear();
            shelf.view.open = true;
            shelf.view.order = order;
            shelf.view.conv = conv;
            shelf.view.items.clear();
            shelf.view.more = true;
            shelf.turn
        };
        let usage = self.0.runtime.api().media_usage();
        let cache = self.0.media.cache().clone();
        let size = async {
            let bytes = tokio::task::spawn_blocking(move || cache.size().unwrap_or(0))
                .await
                .unwrap_or(0);
            let mut state = self.state();
            if state.shelf.turn == turn {
                state.shelf.view.cache_bytes = bytes;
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
                    shelf.view.used = usage.bytes;
                    shelf.view.quota = usage.quota;
                    shelf.view.files = usage.files;
                }
                Err(error) => shelf.view.error = Some(error),
            }
        }
        self.storage_more().await;
    }

    pub(crate) async fn storage_more(&self) {
        let (query, turn) = {
            let mut state = self.state();
            let shelf = &mut state.shelf;
            if !shelf.view.open || shelf.view.loading || !shelf.view.more {
                return;
            }
            shelf.view.loading = true;
            let query = MineQuery {
                order: shelf.view.order,
                conversation_id: shelf.view.conv,
                cursor: shelf.cursor.clone(),
                limit: PAGE,
            };
            let turn = shelf.turn;
            self.publish_storage(&state);
            (query, turn)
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
        match page {
            Ok(page) => {
                let hidden: BTreeSet<Uuid> = shelf
                    .undo
                    .as_ref()
                    .map(|undo| undo.ids.iter().copied().collect())
                    .unwrap_or_default();
                let items: Vec<ChatStored> = page
                    .items
                    .into_iter()
                    .filter(|item| !hidden.contains(&item.id))
                    .map(|item| {
                        let is_known = known.contains(&item.id);
                        stored(item, is_known)
                    })
                    .collect();
                for item in &items {
                    state.media.insert(item.id, item.conv);
                }
                let shelf = &mut state.shelf;
                shelf.view.items.extend(items);
                shelf.view.more = page.next_cursor.is_some();
                shelf.cursor = page.next_cursor;
                shelf.view.error = None;
            }
            Err(error) => shelf.view.error = Some(error),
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
        shelf.view.items.clear();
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

    pub(crate) async fn cache_size(&self) -> Result<u64, ChatError> {
        let cache = self.0.media.cache().clone();
        let bytes = tokio::task::spawn_blocking(move || cache.size())
            .await
            .map_err(|_| ChatError::Store)??;
        let mut state = self.state();
        if state.shelf.view.cache_bytes != bytes {
            state.shelf.view.cache_bytes = bytes;
            self.publish_storage(&state);
        }
        Ok(bytes)
    }

    pub(crate) async fn cache_clear(&self) -> Result<u64, ChatError> {
        let cache = self.0.media.cache().clone();
        let freed = tokio::task::spawn_blocking(move || cache.clear())
            .await
            .map_err(|_| ChatError::Store)??;
        self.0.media.downloads().states().clear();
        let mut state = self.state();
        state.shelf.view.cache_bytes = 0;
        self.publish_storage(&state);
        Ok(freed)
    }

    pub(crate) fn forget_storage(&self, state: &mut State) {
        state.shelf = Shelf::default();
        self.publish_storage(state);
    }

    pub(crate) fn publish_storage(&self, state: &State) {
        let shelf = &state.shelf;
        let mut view = shelf.view.clone();
        view.selected = shelf.selected.iter().copied().collect();
        view.undo_until = shelf.undo.as_ref().map(|undo| undo.until);
        view.undo_count = shelf.undo.as_ref().map_or(0, |undo| undo.ids.len() as u32);
        let slice = &self.0.slices.storage;
        if slice.read(|current| *current != view) {
            slice.set(view);
        }
    }
}
