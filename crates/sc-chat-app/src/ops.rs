use sc_chat::envelope::Content;
use sc_chat::{ClientId, ConvId, DeleteScope, DeliveryState, MessageTarget, Seq};
use sc_chat_runtime::EMOJI_MAX_BYTES;
use sc_rpc::RpcError;
use uuid::Uuid;

use crate::actions::actions_of;
use crate::chat::Chat;
use crate::compose::closed;
use crate::error::rpc_error;
use crate::thread::{Change, Overlay};

enum Removal {
    Pending(ClientId),
    Everyone(ClientId, Seq),
    Me(ClientId, Seq),
}

fn forbidden() -> RpcError {
    RpcError::new("forbidden", "this action is not allowed on the message")
}

impl Chat {
    pub(crate) async fn react(
        &self,
        conv: ConvId,
        id: ClientId,
        emoji: String,
    ) -> Result<(), RpcError> {
        if emoji.is_empty() || emoji.len() > EMOJI_MAX_BYTES {
            return Err(RpcError::new("invalid", "bad emoji"));
        }
        let (seq, on) = self.target(conv, id, |message, allowed| {
            let on = !message
                .reactions
                .iter()
                .any(|group| group.emoji == emoji && group.mine);
            (allowed.react, on)
        })?;
        let change = Change::React {
            emoji: emoji.clone(),
            on,
        };
        self.queue_change(
            conv,
            seq,
            change,
            Content::Reaction {
                target: seq,
                emoji,
                on,
            },
        )
        .await
    }

    pub(crate) async fn pin(
        &self,
        conv: ConvId,
        id: ClientId,
        pinned: bool,
    ) -> Result<(), RpcError> {
        let (seq, ()) = self.target(conv, id, |_, allowed| {
            (if pinned { allowed.pin } else { allowed.unpin }, ())
        })?;
        let change = Change::Pin { on: pinned };
        self.queue_change(
            conv,
            seq,
            change,
            Content::Pin {
                target: seq,
                on: pinned,
            },
        )
        .await
    }

    fn target<T>(
        &self,
        conv: ConvId,
        id: ClientId,
        check: impl FnOnce(&sc_chat::Message, &crate::actions::MessageActions) -> (bool, T),
    ) -> Result<(Seq, T), RpcError> {
        let now = self.0.clock.now_ms();
        let me = self.0.status.borrow().chat.user_id.clone();
        let state = self.state();
        let thread = state.threads.get(&conv).ok_or_else(closed)?;
        let summary = thread.summary.as_ref().ok_or_else(closed)?;
        let message = thread
            .window
            .find(id)
            .map(|message| thread.shown(message))
            .ok_or_else(|| RpcError::new("not_found", "the message is not in the thread"))?;
        let room_mod = state.room_mods.contains(&conv);
        let allowed = actions_of(
            &message,
            summary,
            now,
            false,
            room_mod,
            me.as_deref(),
            &thread.members,
        );
        let (ok, value) = check(&message, &allowed);
        match (ok, message.seq) {
            (true, Some(seq)) => Ok((seq, value)),
            _ => Err(forbidden()),
        }
    }

    async fn queue_change(
        &self,
        conv: ConvId,
        target: Seq,
        change: Change,
        content: Content,
    ) -> Result<(), RpcError> {
        let item = Uuid::new_v4();
        self.0
            .runtime
            .queue(conv, Some(item), content)
            .await
            .map_err(rpc_error)?;
        {
            let mut state = self.state();
            if let Some(thread) = state.threads.get_mut(&conv) {
                thread.stamp += 1;
                thread.overlay.push(Overlay {
                    item,
                    target,
                    change,
                });
            }
        }
        self.publish_thread(conv);
        self.settle_thread(conv).await;
        Ok(())
    }

    pub(crate) async fn delete(
        &self,
        conv: ConvId,
        ids: Vec<ClientId>,
        for_all: bool,
    ) -> Result<(), RpcError> {
        let drops = {
            let now = self.0.clock.now_ms();
            let me = self.0.status.borrow().chat.user_id.clone();
            let state = self.state();
            let thread = state.threads.get(&conv).ok_or_else(closed)?;
            let summary = thread.summary.as_ref().ok_or_else(closed)?;
            let room_mod = state.room_mods.contains(&conv);
            let mut drops = Vec::new();
            for id in ids {
                let Some(message) = thread.window.find(id) else {
                    continue;
                };
                let allowed = actions_of(
                    message,
                    summary,
                    now,
                    false,
                    room_mod,
                    me.as_deref(),
                    &thread.members,
                );
                drops.push(match (message.seq, for_all) {
                    (None, _) => Removal::Pending(id),
                    (Some(seq), true) if allowed.delete_for_all => Removal::Everyone(id, seq),
                    (Some(_), true) => return Err(forbidden()),
                    (Some(seq), false) => Removal::Me(id, seq),
                });
            }
            drops
        };
        let runtime = &self.0.runtime;
        for removal in drops {
            let (target, scope) = match removal {
                Removal::Pending(id) => (MessageTarget::Pending(id), DeleteScope::Me),
                Removal::Everyone(_, seq) => (MessageTarget::Seq(seq), DeleteScope::Everyone),
                Removal::Me(_, seq) => (MessageTarget::Seq(seq), DeleteScope::Me),
            };
            runtime
                .delete_message(conv, target, scope)
                .await
                .map_err(rpc_error)?;
            let mut state = self.state();
            let Some(thread) = state.threads.get_mut(&conv) else {
                continue;
            };
            match removal {
                Removal::Pending(id) | Removal::Me(id, _) => {
                    thread.window.remove(id);
                }
                Removal::Everyone(id, _) => thread.window.mark_deleted(id),
            }
        }
        self.settle_thread(conv).await;
        Ok(())
    }

    pub(crate) async fn retry(&self, conv: ConvId, id: ClientId) -> Result<(), RpcError> {
        let known = {
            let state = self.state();
            let thread = state.threads.get(&conv).ok_or_else(closed)?;
            let post = thread
                .window
                .find(id)
                .is_some_and(|message| message.state == DeliveryState::Failed);
            post || thread
                .outbox
                .iter()
                .any(|entry| entry.client_id == id && entry.failed)
        };
        if !known {
            return Err(RpcError::new("not_found", "nothing to retry"));
        }
        self.0.runtime.retry(id).await.map_err(rpc_error)?;
        {
            let mut state = self.state();
            if let Some(thread) = state.threads.get_mut(&conv) {
                thread.stamp += 1;
                if let Some(message) = thread.window.find_mut(id) {
                    message.state = DeliveryState::Pending;
                }
                if thread.compose.item == Some(id) {
                    thread.compose.failed = false;
                }
            }
        }
        self.settle_thread(conv).await;
        Ok(())
    }
}
