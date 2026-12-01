use sc_chat::{
    ClientId, ConvId, ConversationKind, ConversationSummary, DeliveryState, EDIT_WINDOW_MS,
    MemberRole, MemberState, Message, MessageBody, Millis,
};
use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::chat::Chat;
use crate::compose::closed;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MessageActions {
    pub retry: bool,
    pub reply: bool,
    pub react: bool,
    pub forward: bool,
    pub copy: bool,
    pub edit: bool,
    pub pin: bool,
    pub unpin: bool,
    pub discard: bool,
    pub delete: bool,
    pub delete_for_all: bool,
    pub report: bool,
}

impl Chat {
    pub(crate) fn actions(
        &self,
        conv: ConvId,
        client_id: ClientId,
    ) -> Result<MessageActions, RpcError> {
        let now = self.0.clock.now_ms();
        let state = self.state();
        let thread = state.threads.get(&conv).ok_or_else(closed)?;
        let message = thread
            .window
            .find(client_id)
            .map(|message| thread.shown(message))
            .ok_or_else(|| RpcError::new("not_found", "the message is not in the thread"))?;
        let summary = thread.summary.as_ref().ok_or_else(closed)?;
        let failed_action = message.seq.is_some_and(|seq| {
            thread
                .outbox
                .iter()
                .any(|entry| entry.failed && entry.target_seq == Some(seq))
        });
        Ok(actions_of(&message, summary, now, failed_action))
    }
}

pub(crate) fn actions_of(
    message: &Message,
    summary: &ConversationSummary,
    now: Millis,
    failed_action: bool,
) -> MessageActions {
    let sent = message.seq.is_some();
    let text = matches!(message.body, MessageBody::Text(_));
    let active = summary.state == MemberState::Active;
    let pins = sent && text && can_pin(summary);
    MessageActions {
        retry: message.state == DeliveryState::Failed || failed_action,
        reply: sent && text && active,
        react: sent && text && active,
        forward: sent
            && text
            && !matches!(
                summary.kind,
                ConversationKind::Room | ConversationKind::Public
            )
            && summary.state != MemberState::Invited,
        copy: matches!(&message.body, MessageBody::Text(rich) if !rich.text.is_empty()),
        edit: active && editable(message, now),
        pin: pins && !message.pinned,
        unpin: pins && message.pinned,
        discard: !sent,
        delete: sent,
        delete_for_all: for_all(message, summary),
        report: !message.mine && sent && text,
    }
}

pub(crate) fn editable(message: &Message, now: Millis) -> bool {
    message.mine
        && message.seq.is_some()
        && matches!(message.body, MessageBody::Text(_))
        && now - message.ts < EDIT_WINDOW_MS
        && message.expires_at.is_none_or(|at| at > now)
}

pub(crate) fn for_all(message: &Message, summary: &ConversationSummary) -> bool {
    if message.seq.is_none() || message.body == MessageBody::Deleted {
        return false;
    }
    if message.mine {
        return summary.kind != ConversationKind::Saved;
    }
    moderates(summary)
}

fn admin(summary: &ConversationSummary) -> bool {
    matches!(summary.role, MemberRole::Owner | MemberRole::Admin)
}

fn moderates(summary: &ConversationSummary) -> bool {
    match summary.kind {
        ConversationKind::Public => admin(summary) && summary.state == MemberState::Active,
        ConversationKind::Group => admin(summary),
        _ => false,
    }
}

fn can_pin(summary: &ConversationSummary) -> bool {
    if summary.state != MemberState::Active {
        return false;
    }
    matches!(
        summary.kind,
        ConversationKind::Direct | ConversationKind::Saved
    ) || moderates(summary)
}
