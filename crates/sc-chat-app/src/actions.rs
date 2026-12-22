use sc_chat::sc_chat_wire::msg::is_webhook_user;
use sc_chat::{
    ClientId, ConvId, ConversationKind, ConversationSummary, DeliveryState, EDIT_WINDOW_MS, Member,
    MemberRole, MemberState, Message, MessageBody, Millis, is_star_chat,
};
use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::chat::Chat;
use crate::compose::closed;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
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
    pub can_sanction: bool,
}

impl Chat {
    pub(crate) fn actions(
        &self,
        conv: ConvId,
        client_id: ClientId,
    ) -> Result<MessageActions, RpcError> {
        let now = self.0.clock.now_ms();
        let me = self.0.status.borrow().chat.user_id.clone();
        let state = self.state();
        let thread = state.threads.get(&conv).ok_or_else(closed)?;
        let message = thread
            .window
            .find(client_id)
            .map(|message| thread.shown(message))
            .ok_or_else(|| RpcError::new("not_found", "the message is not in the thread"))?;
        let summary = thread.summary.as_ref().ok_or_else(closed)?;
        let room_mod = state.room_mods.contains(&conv);
        let failed_action = message.seq.is_some_and(|seq| {
            thread
                .outbox
                .iter()
                .any(|entry| entry.failed && entry.target_seq == Some(seq))
        });
        Ok(actions_of(
            &message,
            summary,
            now,
            failed_action,
            room_mod,
            me.as_deref(),
            &thread.members,
        ))
    }
}

pub(crate) fn actions_of(
    message: &Message,
    summary: &ConversationSummary,
    now: Millis,
    failed_action: bool,
    room_moderator: bool,
    me: Option<&str>,
    members: &[Member],
) -> MessageActions {
    let sent = message.seq.is_some();
    let text = matches!(message.body, MessageBody::Text(_));
    let active = summary.state == MemberState::Active;
    let pins = sent && text && can_pin(summary, room_moderator);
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
        delete_for_all: for_all(message, summary, room_moderator),
        report: !message.mine && sent && text && !is_webhook_user(&message.sender),
        can_sanction: can_sanction(summary, &message.sender, me, members),
    }
}

pub(crate) fn editable(message: &Message, now: Millis) -> bool {
    message.mine
        && message.seq.is_some()
        && matches!(message.body, MessageBody::Text(_))
        && now - message.ts < EDIT_WINDOW_MS
        && message.expires_at.is_none_or(|at| at > now)
}

pub(crate) fn for_all(
    message: &Message,
    summary: &ConversationSummary,
    room_moderator: bool,
) -> bool {
    if message.seq.is_none() || message.body == MessageBody::Deleted {
        return false;
    }
    if message.mine {
        return summary.kind != ConversationKind::Saved;
    }
    moderates(summary, room_moderator)
}

fn admin(summary: &ConversationSummary) -> bool {
    matches!(summary.role, MemberRole::Owner | MemberRole::Admin)
}

pub(crate) fn is_public_staff(summary: &ConversationSummary) -> bool {
    summary.kind == ConversationKind::Public
        && admin(summary)
        && summary.state == MemberState::Active
}

pub(crate) fn can_sanction(
    summary: &ConversationSummary,
    target: &str,
    me: Option<&str>,
    staff: &[Member],
) -> bool {
    if !is_public_staff(summary)
        || target.is_empty()
        || me == Some(target)
        || is_webhook_user(target)
    {
        return false;
    }
    if summary.role == MemberRole::Owner {
        return true;
    }
    !staff
        .iter()
        .any(|member| member.user.id == target && member.role != MemberRole::Member)
}

pub(crate) fn moderates(summary: &ConversationSummary, room_moderator: bool) -> bool {
    match summary.kind {
        ConversationKind::Room => room_moderator,
        ConversationKind::Public => is_public_staff(summary),
        ConversationKind::Group => admin(summary) && summary.state == MemberState::Active,
        _ => false,
    }
}

pub(crate) fn can_pin(summary: &ConversationSummary, room_moderator: bool) -> bool {
    if summary.state != MemberState::Active {
        return false;
    }
    matches!(
        summary.kind,
        ConversationKind::Direct | ConversationKind::Saved
    ) || moderates(summary, room_moderator)
}

pub(crate) fn has_timer(summary: &ConversationSummary) -> bool {
    !is_star_chat(summary.id)
        && matches!(
            summary.kind,
            ConversationKind::Direct | ConversationKind::Group
        )
}

pub(crate) fn can_set_timer(summary: &ConversationSummary) -> bool {
    if !has_timer(summary) || summary.state != MemberState::Active {
        return false;
    }
    summary.kind == ConversationKind::Direct || admin(summary)
}
