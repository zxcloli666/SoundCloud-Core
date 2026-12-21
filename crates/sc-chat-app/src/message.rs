use sc_chat::outbox::OutboxEntry;
use sc_chat::{
    ClientId, DeliveryState, Embed, Forwarded, Message, MessageBody, MessageClass, Millis,
    ReactionGroup, Seq, SystemEvent, UserId, WebhookAuthor,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::album_layout::{ChatAlbumBox, album_layout};
use crate::conv::media_src;
use crate::segments::{ChatSegment, segments};

const SNIPPET_MAX: usize = 140;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatMsgKind {
    Text,
    System,
    Deleted,
    Locked,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatTick {
    Sending,
    Sent,
    Delivered,
    Read,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatFailedKind {
    Edit,
    React,
    Pin,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatFailed {
    pub client_id: ClientId,
    pub kind: ChatFailedKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatWebhookAuthor {
    pub name: String,
    pub source: String,
    pub avatar: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatReply {
    pub seq: Seq,
    pub client_id: Option<ClientId>,
    pub author: Option<UserId>,
    pub webhook_name: Option<String>,
    pub kind: Option<ChatMsgKind>,
    pub snippet: String,
    pub has_media: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatMsg {
    pub client_id: ClientId,
    pub seq: Option<Seq>,
    pub author: UserId,
    pub webhook: Option<ChatWebhookAuthor>,
    pub mine: bool,
    pub at: Millis,
    pub edited_at: Option<Millis>,
    pub expires_at: Option<Millis>,
    pub kind: ChatMsgKind,
    pub parts: Vec<ChatSegment>,
    pub system: Option<SystemEvent>,
    pub reply: Option<ChatReply>,
    pub forward: Option<Forwarded>,
    pub embeds: Vec<Embed>,
    pub media: Vec<Uuid>,
    pub album: Option<ChatAlbumBox>,
    pub reactions: Vec<ReactionGroup>,
    pub pinned: bool,
    pub tick: Option<ChatTick>,
    pub mentions_me: bool,
    pub first: bool,
    pub last: bool,
    pub failed: Vec<ChatFailed>,
}

pub(crate) struct Peers {
    pub(crate) read: Seq,
    pub(crate) delivered: Seq,
}

pub(crate) struct Place {
    pub(crate) first: bool,
    pub(crate) last: bool,
}

impl ChatMsg {
    pub(crate) fn of(
        message: &Message,
        quoted: Option<&Message>,
        peers: &Peers,
        place: Place,
        outbox: &[OutboxEntry],
    ) -> Self {
        Self {
            client_id: message.client_id,
            seq: message.seq,
            author: message.sender.clone(),
            webhook: message.webhook.as_ref().map(webhook_of),
            mine: message.mine,
            at: message.ts,
            edited_at: message.edited_at,
            expires_at: message.expires_at,
            kind: kind_of(&message.body),
            parts: match &message.body {
                MessageBody::Text(rich) => segments(rich, &message.embeds),
                _ => Vec::new(),
            },
            system: match &message.body {
                MessageBody::System(event) => Some(event.clone()),
                _ => None,
            },
            reply: message.reply_to.map(|seq| reply_of(seq, quoted)),
            forward: message.forwarded_from.clone(),
            embeds: message.embeds.clone(),
            media: message
                .attachments
                .iter()
                .map(|attachment| attachment.media_id)
                .collect(),
            album: (!message.attachments.is_empty()).then(|| {
                let sizes: Vec<(u32, u32)> = message
                    .attachments
                    .iter()
                    .map(|attachment| (attachment.w, attachment.h))
                    .collect();
                album_layout(&sizes)
            }),
            reactions: message.reactions.clone(),
            pinned: message.pinned,
            tick: message.mine.then(|| tick_of(message, peers)),
            mentions_me: message.mentions_me,
            first: place.first,
            last: place.last,
            failed: failed_on(message.seq, outbox),
        }
    }
}

pub(crate) fn kind_of(body: &MessageBody) -> ChatMsgKind {
    match body {
        MessageBody::Text(_) => ChatMsgKind::Text,
        MessageBody::System(_) => ChatMsgKind::System,
        MessageBody::Deleted => ChatMsgKind::Deleted,
        MessageBody::Locked => ChatMsgKind::Locked,
        MessageBody::Unknown => ChatMsgKind::Unknown,
    }
}

fn webhook_of(webhook: &WebhookAuthor) -> ChatWebhookAuthor {
    ChatWebhookAuthor {
        name: webhook.name.clone(),
        source: webhook.source.clone(),
        avatar: webhook
            .avatar
            .as_ref()
            .map(|avatar| media_src(avatar.media_id, "image")),
    }
}

fn reply_of(seq: Seq, quoted: Option<&Message>) -> ChatReply {
    let Some(quoted) = quoted else {
        return ChatReply {
            seq,
            client_id: None,
            author: None,
            webhook_name: None,
            kind: None,
            snippet: String::new(),
            has_media: false,
        };
    };
    ChatReply {
        seq,
        client_id: Some(quoted.client_id),
        author: Some(quoted.sender.clone()),
        webhook_name: quoted.webhook.as_ref().map(|webhook| webhook.name.clone()),
        kind: Some(kind_of(&quoted.body)),
        snippet: snippet(quoted),
        has_media: !quoted.attachments.is_empty(),
    }
}

pub(crate) fn snippet(message: &Message) -> String {
    let text = match &message.body {
        MessageBody::Text(rich) if !rich.text.trim().is_empty() => rich.text.as_str(),
        MessageBody::Text(_) => message
            .embeds
            .first()
            .map_or("", |embed| embed.title.as_str()),
        _ => "",
    };
    one_line(text)
}

fn one_line(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= SNIPPET_MAX {
        return line;
    }
    let mut cut: String = line.chars().take(SNIPPET_MAX - 1).collect();
    cut.push('…');
    cut
}

fn tick_of(message: &Message, peers: &Peers) -> ChatTick {
    let Some(seq) = message.seq else {
        return match message.state {
            DeliveryState::Failed => ChatTick::Failed,
            _ => ChatTick::Sending,
        };
    };
    if message.state == DeliveryState::Read || peers.read >= seq {
        ChatTick::Read
    } else if message.state == DeliveryState::Delivered || peers.delivered >= seq {
        ChatTick::Delivered
    } else {
        ChatTick::Sent
    }
}

fn failed_on(seq: Option<Seq>, outbox: &[OutboxEntry]) -> Vec<ChatFailed> {
    let Some(seq) = seq else {
        return Vec::new();
    };
    outbox
        .iter()
        .filter(|entry| entry.failed && entry.target_seq == Some(seq))
        .filter_map(|entry| {
            let kind = match entry.class {
                MessageClass::Edit => ChatFailedKind::Edit,
                MessageClass::React => ChatFailedKind::React,
                MessageClass::Pin => ChatFailedKind::Pin,
                _ => return None,
            };
            Some(ChatFailed {
                client_id: entry.client_id,
                kind,
            })
        })
        .collect()
}
