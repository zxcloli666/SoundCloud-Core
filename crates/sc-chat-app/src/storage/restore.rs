use sc_chat::api::wire::MediaSelection;
use sc_chat::{ChatError, MineOrder};
use sc_rpc::RpcError;

use super::undo::CHUNK;
use super::{ChatStorageOutcome, ChatStored};
use crate::chat::{Chat, State};
use crate::error::rpc_error;

const OUTCOME_MS: u64 = 6_000;

impl Chat {
    pub(crate) async fn media_restore(&self) -> Result<u32, RpcError> {
        let now = self.0.clock.now_ms();
        let held = {
            let mut state = self.state();
            if state.shelf.view.restoring {
                return Err(RpcError::new("busy", "restore is already running"));
            }
            let held = state
                .shelf
                .undo
                .as_ref()
                .filter(|undo| undo.until > now)
                .map(|undo| (undo.ids.clone(), undo.all, undo.turn));
            if held.is_some() {
                state.shelf.view.restoring = true;
                state.shelf.view.undo_error = None;
                state.shelf.view.undo_quota_used = None;
                state.shelf.view.undo_quota_limit = None;
                self.publish_storage(&state);
            }
            held
        };
        let Some((ids, all, turn)) = held else {
            return Err(RpcError::new("expired", "the delete can not be undone now"));
        };
        let api = self.0.runtime.api().clone();
        let mut restored = 0u32;
        let mut missed = 0u32;
        let mut usage = None;
        let result: Result<(), ChatError> = if all {
            match api.restore_media(&MediaSelection::all()).await {
                Ok(answer) => {
                    restored = answer.restored;
                    missed = answer.missed;
                    usage = Some((answer.used, answer.quota));
                    Ok(())
                }
                Err(error) => Err(error),
            }
        } else {
            let mut err = None;
            for chunk in ids.chunks(CHUNK) {
                match api
                    .restore_media(&MediaSelection::ids(chunk.to_vec()))
                    .await
                {
                    Ok(answer) => {
                        restored = restored.saturating_add(answer.restored);
                        missed = missed.saturating_add(answer.missed);
                        usage = Some((answer.used, answer.quota));
                    }
                    Err(error) => {
                        err = Some(error);
                        break;
                    }
                }
            }
            err.map_or(Ok(()), Err)
        };
        match result {
            Ok(()) => {
                self.revive_pictures(&ids);
                let mut reload_items = false;
                let outcome_turn = {
                    let mut state = self.state();
                    state.shelf.view.restoring = false;
                    let shelf = &mut state.shelf;
                    if shelf.undo.as_ref().is_some_and(|undo| undo.turn == turn)
                        && let Some(undo) = shelf.undo.take()
                    {
                        if undo.all || missed > 0 {
                            reload_items = shelf.view.open;
                        } else {
                            let filter = shelf.view.conv;
                            restore_removed(
                                &mut shelf.view.files,
                                &mut shelf.view.conversations,
                                &undo.items,
                            );
                            let items_back: Vec<ChatStored> = undo
                                .items
                                .into_iter()
                                .filter(|item| filter.is_none_or(|c| item.conv == c))
                                .collect();
                            for item in &items_back {
                                if !shelf.view.items.iter().any(|cur| cur.id == item.id) {
                                    shelf.view.items.push(item.clone());
                                }
                            }
                            sort_items(&mut shelf.view.items, shelf.view.order);
                        }
                    }
                    if let Some((used, quota)) = usage {
                        shelf.view.used = used;
                        shelf.view.quota = quota;
                        self.sync_config_meter(used, quota);
                    }
                    let ot = set_outcome(
                        &mut state,
                        ChatStorageOutcome::Restored { restored, missed },
                    );
                    self.publish_storage(&state);
                    ot
                };
                self.arm_outcome_clear(outcome_turn);
                if reload_items {
                    let (order, conv) = {
                        let s = self.state();
                        (s.shelf.view.order, s.shelf.view.conv)
                    };
                    self.storage_open(order, conv).await;
                }
                Ok(restored)
            }
            Err(error) => {
                let outcome_turn = {
                    let mut state = self.state();
                    state.shelf.view.restoring = false;
                    let still_live = state
                        .shelf
                        .undo
                        .as_ref()
                        .is_some_and(|u| u.turn == turn && u.until > self.0.clock.now_ms());
                    let mut ot = None;
                    match &error {
                        ChatError::QuotaExceeded { used, quota } if still_live => {
                            state.shelf.view.undo_error = Some(error.clone());
                            state.shelf.view.undo_quota_used = Some(*used);
                            state.shelf.view.undo_quota_limit = Some(*quota);
                        }
                        ChatError::QuotaExceeded { used, quota } => {
                            state.shelf.undo = None;
                            ot = Some(set_outcome(
                                &mut state,
                                ChatStorageOutcome::Quota {
                                    used: *used,
                                    quota: *quota,
                                },
                            ));
                        }
                        _ if still_live => {
                            state.shelf.view.undo_error = Some(error.clone());
                        }
                        _ => {
                            state.shelf.undo = None;
                            ot = Some(set_outcome(
                                &mut state,
                                ChatStorageOutcome::Failed {
                                    error: error.clone(),
                                },
                            ));
                        }
                    }
                    self.publish_storage(&state);
                    ot
                };
                if let Some(ot) = outcome_turn {
                    self.arm_outcome_clear(ot);
                }
                Err(rpc_error(error))
            }
        }
    }

    fn arm_outcome_clear(&self, turn: u64) {
        let weak = self.weak();
        let clock = self.0.clock.clone();
        self.0.handle.spawn(async move {
            clock.sleep(OUTCOME_MS).await;
            if let Some(inner) = weak.upgrade() {
                let chat = Chat(inner);
                let mut state = chat.state();
                if state.shelf.outcome_turn == turn
                    && state.shelf.view.undo_outcome.take().is_some()
                {
                    chat.publish_storage(&state);
                }
            }
        });
    }
}

fn set_outcome(state: &mut State, outcome: ChatStorageOutcome) -> u64 {
    state.shelf.outcome_turn += 1;
    state.shelf.view.undo_outcome = Some(outcome);
    state.shelf.outcome_turn
}

fn restore_removed(
    files: &mut u32,
    conversations: &mut Vec<super::ChatStorageConv>,
    restored: &[ChatStored],
) {
    for item in restored {
        *files = files.saturating_add(1);
        if let Some(row) = conversations.iter_mut().find(|c| c.id == item.conv) {
            row.files = row.files.saturating_add(1);
            row.bytes = row.bytes.saturating_add(item.bytes);
        } else {
            conversations.push(super::ChatStorageConv {
                id: item.conv,
                bytes: item.bytes,
                files: 1,
                gone: false,
            });
        }
    }
    conversations.sort_by_key(|a| std::cmp::Reverse(a.bytes));
}

fn sort_items(items: &mut [ChatStored], order: MineOrder) {
    match order {
        MineOrder::New => items.sort_by_key(|item| std::cmp::Reverse(item.at)),
        MineOrder::Old => items.sort_by_key(|item| item.at),
        MineOrder::Big => {
            items.sort_by_key(|item| (std::cmp::Reverse(item.bytes), std::cmp::Reverse(item.at)))
        }
    }
}
