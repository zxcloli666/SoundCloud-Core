use std::collections::HashMap;

use sc_chat::{
    ConvId, ConversationKind, ConversationSummary, MemberRole, MemberState, Message, Millis,
    NotifyLevel, PreviewKind, STAR_CHAT_TITLE, UserId, is_star_chat,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::MEDIA_ROUTE;
use crate::mute::muted;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatConv {
    pub id: ConvId,
    pub kind: ConversationKind,
    pub title: Option<String>,
    pub avatar: Option<String>,
    pub peer: Option<UserId>,
    pub members: u32,
    pub role: MemberRole,
    pub state: MemberState,
    pub slow_mode_s: u32,
    pub last: Option<ChatConvLast>,
    pub unread: u32,
    pub mention: bool,
    pub muted: bool,
    pub muted_until: Option<Millis>,
    pub notify: NotifyLevel,
    pub pinned: bool,
    pub archived: bool,
    pub request: bool,
    pub ttl: Option<u32>,
    pub draft: bool,
    pub locked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatConvLast {
    pub author: UserId,
    pub mine: bool,
    pub kind: PreviewKind,
    pub snippet: String,
    pub at: Millis,
    pub expires_at: Option<Millis>,
}

impl ChatConv {
    pub(crate) fn of(summary: &ConversationSummary, me: Option<&str>, now: Millis) -> Self {
        let muted = muted(summary, now);
        Self {
            id: summary.id,
            kind: summary.kind,
            title: title_of(summary),
            avatar: avatar_of(summary),
            peer: summary.peer.as_ref().map(|peer| peer.id.clone()),
            members: summary.member_count,
            role: summary.role,
            state: summary.state,
            slow_mode_s: summary.slow_mode_s,
            last: summary.preview.as_ref().map(|preview| ChatConvLast {
                mine: me == Some(preview.sender.as_str()),
                author: preview.sender.clone(),
                kind: preview.kind,
                snippet: preview.text.clone(),
                at: preview.ts,
                expires_at: preview.expires_at,
            }),
            unread: summary.unread,
            mention: summary.mentions > 0,
            muted: muted.on,
            muted_until: muted.until,
            notify: summary.notify,
            pinned: summary.pinned_at.is_some(),
            archived: summary.archived,
            request: summary.state == MemberState::Invited,
            ttl: if is_star_chat(summary.id) {
                None
            } else {
                summary.ttl_s
            },
            draft: summary.has_draft,
            locked: summary.history_locked,
        }
    }
}

pub(crate) fn avatar_media(summary: &ConversationSummary) -> Option<Uuid> {
    if is_star_chat(summary.id) {
        return None;
    }
    match summary.kind {
        ConversationKind::Group => summary.avatar_media_id,
        _ => None,
    }
}

pub(crate) fn webhook_media<'a>(messages: &'a [Message]) -> impl Iterator<Item = Uuid> + 'a {
    messages.iter().filter_map(|message| {
        message
            .webhook
            .as_ref()
            .and_then(|webhook| webhook.avatar.as_ref())
            .map(|avatar| avatar.media_id)
    })
}

pub(crate) fn note_webhook_media(
    media: &mut HashMap<Uuid, ConvId>,
    conv: ConvId,
    messages: &[Message],
) {
    for media_id in webhook_media(messages) {
        media.insert(media_id, conv);
    }
}

pub(crate) fn media_src(media_id: Uuid, variant: &str) -> String {
    format!("/m/{MEDIA_ROUTE}/{media_id}/{variant}")
}

fn title_of(summary: &ConversationSummary) -> Option<String> {
    if is_star_chat(summary.id) {
        return Some(STAR_CHAT_TITLE.to_owned());
    }
    let titled = summary
        .title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .map(str::to_owned);
    let peer = summary.peer.as_ref().map(|peer| peer.name.clone());
    match summary.kind {
        ConversationKind::Saved | ConversationKind::Public => None,
        ConversationKind::Direct => peer.filter(|name| !name.trim().is_empty()).or(titled),
        _ => titled,
    }
}

fn avatar_of(summary: &ConversationSummary) -> Option<String> {
    if is_star_chat(summary.id) {
        return None;
    }
    if let Some(media_id) = avatar_media(summary) {
        return Some(media_src(media_id, "image"));
    }
    let peer = summary
        .peer
        .as_ref()
        .and_then(|peer| peer.avatar_url.clone());
    match summary.kind {
        ConversationKind::Direct => peer.or_else(|| summary.avatar_url.clone()),
        _ => summary.avatar_url.clone().or(peer),
    }
}

#[cfg(test)]
mod tests {
    use sc_chat::testkit::fixtures::summary;
    use sc_chat::{ConversationKind, STAR_CHAT_ID, STAR_CHAT_TITLE, UserRef};
    use uuid::Uuid;

    use super::ChatConv;

    fn peer(name: &str) -> UserRef {
        UserRef {
            id: "200".into(),
            name: name.into(),
            avatar_url: Some("https://i1.sndcdn.com/avatars-peer.jpg".into()),
            permalink: None,
        }
    }

    #[test]
    fn a_direct_chat_is_named_and_drawn_after_the_peer() {
        let mut chat = summary(Uuid::from_u128(1), 1);
        chat.title = Some("old title".into());
        chat.peer = Some(peer("Loli"));
        let view = ChatConv::of(&chat, Some("100"), 0);
        assert_eq!(view.title.as_deref(), Some("Loli"));
        assert_eq!(
            view.avatar.as_deref(),
            Some("https://i1.sndcdn.com/avatars-peer.jpg")
        );
        assert_eq!(view.peer.as_deref(), Some("200"));
    }

    #[test]
    fn a_group_avatar_is_served_by_the_media_route_and_a_blank_title_is_none() {
        let media = Uuid::from_u128(9);
        let mut chat = summary(Uuid::from_u128(2), 1);
        chat.kind = ConversationKind::Group;
        chat.title = Some("   ".into());
        chat.avatar_media_id = Some(media);
        chat.avatar_url = Some("https://example.invalid/a.jpg".into());
        let view = ChatConv::of(&chat, None, 0);
        assert_eq!(view.title, None);
        assert_eq!(view.avatar, Some(format!("/m/chatmedia/{media}/image")));
    }

    #[test]
    fn saved_and_public_chats_leave_the_title_to_the_ui_labels() {
        let mut chat = summary(Uuid::from_u128(3), 1);
        chat.kind = ConversationKind::Saved;
        chat.title = Some("Saved".into());
        assert_eq!(ChatConv::of(&chat, None, 0).title, None);
    }

    #[test]
    fn star_club_uses_fixed_title_and_ignores_group_avatar() {
        let mut chat = summary(STAR_CHAT_ID, 1);
        chat.kind = ConversationKind::Group;
        chat.title = None;
        chat.avatar_media_id = Some(Uuid::from_u128(9));
        chat.avatar_url = Some("https://example.invalid/a.jpg".into());
        chat.ttl_s = Some(3600);
        let view = ChatConv::of(&chat, None, 0);
        assert_eq!(view.title.as_deref(), Some(STAR_CHAT_TITLE));
        assert_eq!(view.avatar, None);
        assert_eq!(view.ttl, None);
    }
}
