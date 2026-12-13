use sc_chat_wire::msg::{ENVELOPE_VERSION, WEBHOOK_NAME_MAX};
use sc_chat_wire::proto::{self, Attachment, Envelope, envelope::Body};

use super::snapshot::{embed_to_wire, meta_to_wire};
use super::{Content, Post, PostWebhook, attachments, text, valid_webhook_source};
use crate::contracts::{
    ChatError, ChatResult, ConversationMeta, EMBEDS_MAX, Embed, EmbedKind, Forwarded, RichText, Seq,
};
use crate::media::ALBUM_MAX;

pub fn encode(content: &Content) -> ChatResult<Envelope> {
    let body = match content {
        Content::Post(post) => return post_envelope(post),
        Content::Edit { target, text } => Body::Edit(proto::Edit {
            target: wire_seq(*target)?,
            text: Some(edited_text(text)?),
        }),
        Content::Delete { target } => Body::Delete(proto::Delete {
            target: wire_seq(*target)?,
        }),
        Content::Reaction { target, emoji, on } => Body::Reaction(proto::Reaction {
            target: wire_seq(*target)?,
            emoji: checked_emoji(emoji)?,
            on: *on,
        }),
        Content::Meta(meta) => return meta_envelope(meta),
        Content::Pin { target, on } => Body::Pin(proto::Pin {
            target: wire_seq(*target)?,
            on: *on,
        }),
        Content::Suggest(track) => Body::Suggest(proto::Suggest {
            track: Some(Box::new(suggested(track)?)),
        }),
        Content::Unknown => return Err(ChatError::Invalid),
    };
    Ok(Envelope {
        v: ENVELOPE_VERSION,
        body: Some(body),
        ..Envelope::default()
    })
}

fn post_envelope(post: &Post) -> ChatResult<Envelope> {
    let empty =
        post.text.text.trim().is_empty() && post.embeds.is_empty() && post.attachments.is_empty();
    let blank_mention = post.mentions.iter().any(String::is_empty);
    let bad_album =
        post.attachments.len() > ALBUM_MAX || !post.attachments.iter().all(attachments::image_ok);
    if empty || blank_mention || bad_album || post.embeds.len() > EMBEDS_MAX {
        return Err(ChatError::Invalid);
    }
    Ok(Envelope {
        v: ENVELOPE_VERSION,
        body: Some(Body::Text(text::to_wire(&post.text)?)),
        reply_to: post.reply_to.map(wire_seq).transpose()?.unwrap_or_default(),
        mentions: post.mentions.clone(),
        embeds: post.embeds.iter().map(embed_to_wire).collect(),
        attachments: post.attachments.clone(),
        forwarded_from: post.forwarded_from.as_ref().map(forwarded).transpose()?,
        webhook: post.webhook.as_deref().map(webhook).transpose()?,
        ..Envelope::default()
    })
}

fn meta_envelope(meta: &ConversationMeta) -> ChatResult<Envelope> {
    let images: Vec<Attachment> = meta
        .avatar
        .iter()
        .chain(meta.backdrop.iter())
        .cloned()
        .collect();
    let same = images.len() == 2 && images[0].media_id == images[1].media_id;
    if same || !images.iter().all(attachments::meta_image_ok) {
        return Err(ChatError::Invalid);
    }
    Ok(Envelope {
        v: ENVELOPE_VERSION,
        body: Some(Body::Meta(meta_to_wire(meta))),
        attachments: images,
        ..Envelope::default()
    })
}

fn edited_text(text: &RichText) -> ChatResult<proto::Text> {
    if text.text.trim().is_empty() {
        return Err(ChatError::Invalid);
    }
    text::to_wire(text)
}

fn suggested(track: &Embed) -> ChatResult<proto::Embed> {
    match track.kind {
        EmbedKind::Track => Ok(embed_to_wire(track)),
        _ => Err(ChatError::Invalid),
    }
}

fn forwarded(from: &Forwarded) -> ChatResult<proto::Forwarded> {
    Ok(proto::Forwarded {
        user_id: from.user_id.clone(),
        name: from.name.clone(),
        sent_at_ms: u64::try_from(from.sent_at_ms).map_err(|_| ChatError::Invalid)?,
    })
}

fn webhook(author: &PostWebhook) -> ChatResult<proto::WebhookAuthor> {
    let name = author.name.trim();
    if name.is_empty() || name.chars().count() > WEBHOOK_NAME_MAX {
        return Err(ChatError::Invalid);
    }
    let raw_source = author.source.trim().to_ascii_lowercase();
    let source = if raw_source.is_empty() {
        "webhook".to_owned()
    } else if valid_webhook_source(&raw_source) {
        raw_source
    } else {
        return Err(ChatError::Invalid);
    };
    if author
        .avatar
        .as_ref()
        .is_some_and(|avatar| !attachments::avatar_ok(avatar))
    {
        return Err(ChatError::Invalid);
    }
    Ok(proto::WebhookAuthor {
        name: name.to_owned(),
        source,
        avatar: author.avatar.clone(),
    })
}

fn checked_emoji(emoji: &str) -> ChatResult<String> {
    match text::is_reaction(emoji) {
        true => Ok(emoji.to_owned()),
        false => Err(ChatError::Invalid),
    }
}

fn wire_seq(seq: Seq) -> ChatResult<u64> {
    u64::try_from(seq)
        .ok()
        .filter(|seq| *seq > 0)
        .ok_or(ChatError::Invalid)
}
