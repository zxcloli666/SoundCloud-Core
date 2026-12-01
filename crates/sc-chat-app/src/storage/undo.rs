use sc_chat::api::wire::MediaSelection;
use sc_chat::{Millis, MineOrder};
use sc_rpc::RpcError;
use uuid::Uuid;

use super::ChatStored;
use crate::chat::Chat;
use crate::error::rpc_error;

const CHUNK: usize = 500;
const WINDOW_S: u32 = 15;

#[derive(Debug)]
pub(crate) struct Undo {
    pub(crate) ids: Vec<Uuid>,
    pub(crate) items: Vec<ChatStored>,
    pub(crate) until: Millis,
    pub(crate) turn: u64,
}

pub(crate) fn undo_window(configured: u32) -> u32 {
    match configured {
        0 => WINDOW_S,
        seconds => seconds,
    }
}

impl Chat {
    pub(crate) async fn storage_delete(&self, ids: Vec<Uuid>) -> Result<(), RpcError> {
        let ids: Vec<Uuid> = match ids.is_empty() {
            true => self.state().shelf.selected.iter().copied().collect(),
            false => ids,
        };
        if ids.is_empty() {
            return Err(RpcError::new("invalid", "nothing to delete"));
        }
        let api = self.0.runtime.api().clone();
        let mut deleted = Vec::new();
        let mut usage = None;
        let mut failed = None;
        for chunk in ids.chunks(CHUNK) {
            match api.delete_media(&MediaSelection::ids(chunk.to_vec())).await {
                Ok(answer) => {
                    deleted.extend_from_slice(chunk);
                    usage = Some((answer.used, answer.quota));
                }
                Err(error) => {
                    failed = Some(error);
                    break;
                }
            }
        }
        if !deleted.is_empty() {
            self.hold_deleted(deleted, usage);
        }
        failed.map_or(Ok(()), |error| Err(rpc_error(error)))
    }

    fn hold_deleted(&self, ids: Vec<Uuid>, usage: Option<(u64, u64)>) {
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
            let (items, kept) = std::mem::take(&mut shelf.view.items)
                .into_iter()
                .partition(|item| ids.contains(&item.id));
            shelf.view.items = kept;
            for id in &ids {
                shelf.selected.remove(id);
            }
            if let Some((used, quota)) = usage {
                shelf.view.used = used;
                shelf.view.quota = quota;
            }
            let held = shelf.undo.take();
            let (undo, lapsed, armed) = match held {
                Some(mut undo) if undo.until > now => {
                    undo.ids.extend(ids);
                    undo.items.extend(items);
                    (undo, None, None)
                }
                held => {
                    let undo = Undo {
                        ids,
                        items,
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
            let ours = state
                .shelf
                .undo
                .as_ref()
                .is_some_and(|undo| undo.turn == turn);
            if !ours {
                return;
            }
            let undo = state.shelf.undo.take();
            self.publish_storage(&state);
            undo.map(|undo| undo.ids).unwrap_or_default()
        };
        self.commit_deleted(ids);
    }

    fn commit_deleted(&self, ids: Vec<Uuid>) {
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

    pub(crate) async fn media_restore(&self) -> Result<u32, RpcError> {
        let now = self.0.clock.now_ms();
        let held = self
            .state()
            .shelf
            .undo
            .as_ref()
            .filter(|undo| undo.until > now)
            .map(|undo| (undo.ids.clone(), undo.turn));
        let Some((ids, turn)) = held else {
            return Err(RpcError::new("expired", "the delete can not be undone now"));
        };
        let api = self.0.runtime.api().clone();
        let mut restored = 0;
        let mut usage = None;
        for chunk in ids.chunks(CHUNK) {
            let answer = api
                .restore_media(&MediaSelection::ids(chunk.to_vec()))
                .await
                .map_err(rpc_error)?;
            restored += answer.restored;
            usage = Some((answer.used, answer.quota));
        }
        let mut state = self.state();
        let shelf = &mut state.shelf;
        if shelf.undo.as_ref().is_some_and(|undo| undo.turn == turn)
            && let Some(undo) = shelf.undo.take()
        {
            shelf.view.items.extend(undo.items);
            let items = &mut shelf.view.items;
            match shelf.view.order {
                MineOrder::New => items.sort_by_key(|item| std::cmp::Reverse(item.at)),
                MineOrder::Old => items.sort_by_key(|item| item.at),
                MineOrder::Big => items.sort_by_key(|item| std::cmp::Reverse(item.bytes)),
            }
        }
        if let Some((used, quota)) = usage {
            shelf.view.used = used;
            shelf.view.quota = quota;
        }
        self.publish_storage(&state);
        Ok(restored)
    }
}
