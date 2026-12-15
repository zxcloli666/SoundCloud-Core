use sc_chat::envelope::{self, Content, Post};
use sc_chat::media::{ALBUM_MAX, ROOM_ALBUM_MAX};
use sc_chat::outbox::OutboxItem;
use sc_chat::sc_chat_wire::prost::Message as _;
use sc_chat::sc_chat_wire::proto::Attachment;
use sc_chat::{
    ChatError, ChatResult, ClientId, ConvId, ConversationKind, CoreEvent, DeleteScope, Events,
    Forwarded, GoneEvent, GoneMessage, HistoryQuery, MediaKind, Message, MessageBody, MessageRef,
    MessageTarget, RichText, SendInput, Seq, SpanKind, TEXT_MAX, UploadState, UserId, embeds,
};
use uuid::Uuid;

use crate::bounds::EMOJI_MAX_BYTES;
use crate::{Core, Runtime};

impl Runtime {
    pub async fn send(&self, input: SendInput) -> ChatResult<Message> {
        let post = match input.forward {
            Some(source) => {
                self.inner
                    .blocking(move |core| forward_of(core, source))
                    .await?
            }
            None => compose_post(&input, Vec::new()),
        };
        self.queue_post(&input, post).await
    }

    pub async fn send_album(&self, input: SendInput, album: Uuid) -> ChatResult<Message> {
        if input.forward.is_some() {
            return Err(ChatError::Invalid);
        }
        let conversation_id = input.conversation_id;
        let attachments = self
            .inner
            .blocking(move |core| album_of(core, conversation_id, album))
            .await?;
        let post = compose_post(&input, attachments);
        self.queue_post(&input, post).await
    }

    pub async fn edit(
        &self,
        conversation_id: ConvId,
        target: Seq,
        text: RichText,
    ) -> ChatResult<Message> {
        if text.text.trim().is_empty() {
            return Err(ChatError::Invalid);
        }
        check_text(&text)?;
        self.queue(conversation_id, None, Content::Edit { target, text })
            .await
    }

    pub async fn react(
        &self,
        conversation_id: ConvId,
        target: Seq,
        emoji: String,
        on: bool,
    ) -> ChatResult<()> {
        if emoji.is_empty() || emoji.len() > EMOJI_MAX_BYTES {
            return Err(ChatError::Invalid);
        }
        let reaction = Content::Reaction { target, emoji, on };
        self.queue(conversation_id, None, reaction)
            .await
            .map(|_| ())
    }

    pub async fn pin(&self, conversation_id: ConvId, target: Seq, on: bool) -> ChatResult<()> {
        self.queue(conversation_id, None, Content::Pin { target, on })
            .await
            .map(|_| ())
    }

    pub async fn delete_message(
        &self,
        conversation_id: ConvId,
        target: MessageTarget,
        scope: DeleteScope,
    ) -> ChatResult<()> {
        let inner = &self.inner;
        match (target, scope) {
            (MessageTarget::Pending(client_id), _) => {
                inner
                    .blocking(move |core| core.outbox.discard(client_id))
                    .await
            }
            (MessageTarget::Seq(seq), DeleteScope::Everyone) => {
                inner.api.delete_message(conversation_id, seq).await?;
                self.kick();
                Ok(())
            }
            (MessageTarget::Seq(seq), DeleteScope::Me) => {
                let gone = GoneMessage {
                    conversation_id,
                    seq,
                };
                inner
                    .blocking(move |core| core.store.hide_messages(&[gone]))
                    .await?;
                inner.tap.emit(CoreEvent::Gone(GoneEvent {
                    conversations: Vec::new(),
                    messages: vec![gone],
                }));
                Ok(())
            }
        }
    }

    pub async fn mark_read(&self, conversation_id: ConvId, seq: Seq) -> ChatResult<()> {
        self.inner
            .blocking(move |core| {
                core.sync.queue_read(conversation_id, seq);
                Ok(())
            })
            .await
    }

    pub async fn queue(
        &self,
        conversation_id: ConvId,
        client_id: Option<ClientId>,
        content: Content,
    ) -> ChatResult<Message> {
        let envelope = envelope::encode(&content)?.encode_to_vec();
        let now = self.inner.clock.now_ms();
        let item = OutboxItem {
            client_id: client_id.unwrap_or_else(Uuid::new_v4),
            conversation_id,
            class: content.class(),
            target_seq: content.target(),
            envelope,
            created_at: now,
            attempts: 0,
            next_at: now,
        };
        let message = self
            .inner
            .blocking(move |core| core.outbox.push(item))
            .await?;
        self.kick_outbox();
        Ok(message)
    }

    async fn queue_post(&self, input: &SendInput, post: Post) -> ChatResult<Message> {
        if post.text.text.trim().is_empty() && post.embeds.is_empty() && post.attachments.is_empty()
        {
            return Err(ChatError::Invalid);
        }
        check_text(&post.text)?;
        self.queue(input.conversation_id, input.client_id, Content::Post(post))
            .await
    }
}

pub fn compose_post(input: &SendInput, attachments: Vec<Attachment>) -> Post {
    Post {
        mentions: mentions(&input.text),
        embeds: embeds::validate_all(&input.embeds)
            .into_iter()
            .take(sc_chat::EMBEDS_MAX)
            .collect(),
        attachments,
        text: input.text.clone(),
        reply_to: input.reply_to,
        forwarded_from: None,
        webhook: None,
    }
}

pub fn check_text(text: &RichText) -> ChatResult<()> {
    if text.text.encode_utf16().count() > TEXT_MAX {
        return Err(ChatError::Invalid);
    }
    Ok(())
}

fn album_of(core: &Core, conversation_id: ConvId, album: Uuid) -> ChatResult<Vec<Attachment>> {
    let uploads = core.store.album_uploads(album)?;
    if uploads.is_empty() {
        return Err(ChatError::NotFound);
    }
    let foreign = uploads.iter().any(|upload| {
        upload.kind != MediaKind::Image
            || upload.conversation_id != conversation_id
            || upload.state == UploadState::Failed
    });
    let room = core
        .store
        .conversation(conversation_id)?
        .is_some_and(|summary| summary.kind == ConversationKind::Room);
    let cap = if room { ROOM_ALBUM_MAX } else { ALBUM_MAX };
    if foreign || uploads.len() > cap {
        return Err(ChatError::Invalid);
    }
    if uploads
        .iter()
        .any(|upload| upload.state != UploadState::Committed)
    {
        return Err(ChatError::NotReady);
    }
    Ok(uploads
        .into_iter()
        .map(|upload| upload.attachment)
        .collect())
}

fn forward_of(core: &Core, source: MessageRef) -> ChatResult<Post> {
    let conversation = core
        .store
        .conversation(source.conversation_id)?
        .ok_or(ChatError::NotFound)?;
    if conversation.kind == ConversationKind::Room {
        return Err(ChatError::Invalid);
    }
    let exact = HistoryQuery {
        before: None,
        after: Some(source.seq - 1),
        limit: 1,
    };
    let message = core
        .store
        .messages(source.conversation_id, &exact)?
        .messages
        .into_iter()
        .find(|message| message.seq == Some(source.seq))
        .ok_or(ChatError::NotFound)?;
    let MessageBody::Text(text) = message.body else {
        return Err(ChatError::Invalid);
    };
    let attachments = message
        .attachments
        .iter()
        .map(|attachment| {
            core.store
                .attachment(source.conversation_id, attachment.media_id)?
                .ok_or(ChatError::NotFound)
        })
        .collect::<ChatResult<Vec<_>>>()?;
    let author = core.store.users(std::slice::from_ref(&message.sender))?;
    let forwarded_from = message.forwarded_from.unwrap_or_else(|| Forwarded {
        name: message
            .webhook
            .as_ref()
            .map(|webhook| webhook.name.clone())
            .unwrap_or_else(|| {
                author
                    .first()
                    .map_or_else(|| message.sender.clone(), |user| user.name.clone())
            }),
        user_id: message.sender,
        sent_at_ms: message.ts,
    });
    Ok(Post {
        mentions: Vec::new(),
        embeds: message.embeds,
        attachments,
        text,
        reply_to: None,
        forwarded_from: Some(forwarded_from),
        webhook: None,
    })
}

pub fn mentions(text: &RichText) -> Vec<UserId> {
    let mut users: Vec<UserId> = Vec::new();
    for span in &text.spans {
        if span.kind == SpanKind::Mention
            && let Some(user) = &span.user_id
            && !users.contains(user)
        {
            users.push(user.clone());
        }
    }
    users
}
