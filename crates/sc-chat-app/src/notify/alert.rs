use sc_chat::{
    ConversationKind, ConversationSummary, EmbedKind, Message, MessageBody, PreviewMode,
    STAR_CHAT_TITLE, SystemKind, UserRef, is_star_chat,
};
use sc_i18n::{Lang, text, text_with};
use sc_notify::{cut_body, one_line};

use super::Reason;
use crate::segments::{ChatSegment, plain, segments};

const HIDDEN: &str = "•••";

pub(crate) struct Said {
    pub(crate) title: Option<String>,
    pub(crate) line: String,
    pub(crate) parts: Vec<ChatSegment>,
}

pub(crate) fn said(
    message: &Message,
    reason: Reason,
    chat: &ConversationSummary,
    users: &[UserRef],
    mode: PreviewMode,
    lang: Lang,
) -> Said {
    let title = (mode != PreviewMode::Hidden).then(|| chat_title(chat, lang));
    if mode != PreviewMode::Full {
        let line = text(lang, "chat.new_message");
        return Said {
            title,
            parts: plain(&line),
            line,
        };
    }
    let mut parts = body(message, reason, lang);
    let crowd = matches!(
        chat.kind,
        ConversationKind::Group | ConversationKind::Room | ConversationKind::Public
    );
    if crowd && !reason.personal() {
        let name = message
            .webhook
            .as_ref()
            .map(|webhook| webhook.name.as_str())
            .or_else(|| {
                users
                    .iter()
                    .find(|user| user.id == message.sender)
                    .map(|user| user.name.as_str())
            })
            .unwrap_or(message.sender.as_str());
        parts.insert(
            0,
            ChatSegment {
                text: format!("{}: ", one_line(name)),
                ..ChatSegment::default()
            },
        );
    }
    let masked: String = parts
        .iter()
        .map(|part| match part.spoiler {
            true => HIDDEN,
            false => part.text.as_str(),
        })
        .collect();
    Said {
        title,
        line: cut_body(&one_line(&masked)),
        parts,
    }
}

pub(crate) fn chat_title(chat: &ConversationSummary, lang: Lang) -> String {
    if is_star_chat(chat.id) {
        return STAR_CHAT_TITLE.to_owned();
    }
    let named = chat
        .title
        .as_deref()
        .or(chat.peer.as_ref().map(|peer| peer.name.as_str()))
        .map(one_line)
        .filter(|name| !name.is_empty());
    named.unwrap_or_else(|| {
        let key = match chat.kind {
            ConversationKind::Room => "chat.room",
            ConversationKind::Group => "chat.group",
            ConversationKind::Public => "chat.public",
            _ => "chat.chat",
        };
        text(lang, key)
    })
}

fn body(message: &Message, reason: Reason, lang: Lang) -> Vec<ChatSegment> {
    if let Reason::Personal(kind) = reason {
        return plain(&text(lang, personal_key(kind)));
    }
    if message.expires_at.is_some() {
        return plain(&text(lang, "chat.new_message"));
    }
    let MessageBody::Text(rich) = &message.body else {
        return plain(&text(lang, "chat.new_message"));
    };
    if !rich.text.trim().is_empty() {
        return segments(rich, &message.embeds);
    }
    let photos = message.attachments.len();
    if photos > 0 {
        return plain(&match photos {
            1 => text(lang, "chat.photo"),
            count => text_with(lang, "chat.photos", &[("count", &count.to_string())]),
        });
    }
    let Some(embed) = message.embeds.first() else {
        return plain(&text(lang, "chat.new_message"));
    };
    let title = one_line(&embed.title);
    plain(&match embed.kind {
        EmbedKind::Track => text_with(lang, "chat.track", &[("title", &title)]),
        EmbedKind::Playlist => text_with(lang, "chat.playlist", &[("title", &title)]),
        EmbedKind::User => text_with(lang, "chat.profile", &[("title", &title)]),
        EmbedKind::RoomInvite => text(lang, "chat.room_invite"),
    })
}

fn personal_key(kind: SystemKind) -> &'static str {
    match kind {
        SystemKind::Kicked => "chat.kicked",
        SystemKind::Removed => "chat.removed",
        SystemKind::Banned => "chat.banned",
        SystemKind::Muted => "chat.muted",
        _ => "chat.host",
    }
}
