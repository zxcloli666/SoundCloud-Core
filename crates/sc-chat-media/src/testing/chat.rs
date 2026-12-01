use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use sc_chat::api::Api;
use sc_chat::envelope::{self, Content};
use sc_chat::media::BackdropStep;
use sc_chat::outbox::{Outbox, OutboxItem};
use sc_chat::sc_chat_wire::prost::Message as _;
use sc_chat::store::Store;
use sc_chat::{
    AvatarChange, BackdropChange, ChatError, ChatResult, ConvId, ConversationMeta,
    ConversationPatch, Message, SendInput, UserId, async_trait,
};
use sc_chat_runtime::compose_post;
use uuid::Uuid;

use crate::Chat;

#[derive(Default)]
pub struct TestChat {
    pub store: Mutex<Option<Arc<Store>>>,
    pub account: Mutex<Option<UserId>>,
    pub kicks: AtomicUsize,
    pub api: Mutex<Option<Arc<Api>>>,
}

#[async_trait]
impl Chat for TestChat {
    fn store(&self) -> Option<Arc<Store>> {
        self.store.lock().unwrap().clone()
    }

    fn account(&self) -> Option<UserId> {
        self.account.lock().unwrap().clone()
    }

    fn album_max(&self, room: bool) -> usize {
        if room { 4 } else { 10 }
    }

    fn kick(&self) {
        self.kicks.fetch_add(1, Ordering::SeqCst);
    }

    async fn send(&self, input: SendInput) -> ChatResult<Message> {
        self.queue(input, Vec::new())
    }

    async fn send_album(&self, input: SendInput, album: Uuid) -> ChatResult<Message> {
        let store = self.store().ok_or(ChatError::NotReady)?;
        let attachments = store
            .album_uploads(album)?
            .into_iter()
            .map(|upload| upload.attachment)
            .collect();
        self.queue(input, attachments)
    }

    async fn set_group_avatar(
        &self,
        conversation_id: ConvId,
        change: AvatarChange,
    ) -> ChatResult<Message> {
        let store = self.store().ok_or(ChatError::NotReady)?;
        let patch = ConversationPatch {
            avatar: Some(change),
            ..ConversationPatch::default()
        };
        let meta = store.next_meta(conversation_id, &patch)?;
        self.queue_content(conversation_id, None, Content::Meta(Box::new(meta)))
    }

    async fn set_backdrop(
        &self,
        conversation_id: ConvId,
        change: BackdropChange,
    ) -> ChatResult<Option<Message>> {
        let store = self.store().ok_or(ChatError::NotReady)?;
        let step = BackdropStep::set(&store, conversation_id, &change)?;
        self.sent(conversation_id, step).await
    }

    async fn set_backdrop_preset(
        &self,
        conversation_id: ConvId,
        preset_id: String,
    ) -> ChatResult<Option<Message>> {
        let store = self.store().ok_or(ChatError::NotReady)?;
        let step = BackdropStep::preset(&store, conversation_id, preset_id)?;
        self.sent(conversation_id, step).await
    }
}

impl TestChat {
    async fn sent(
        &self,
        conversation_id: ConvId,
        step: BackdropStep,
    ) -> ChatResult<Option<Message>> {
        let api = self
            .api
            .lock()
            .unwrap()
            .clone()
            .ok_or(ChatError::NotReady)?;
        let meta: Option<ConversationMeta> = step.send(&api).await?;
        meta.map(|meta| self.queue_content(conversation_id, None, Content::Meta(Box::new(meta))))
            .transpose()
    }

    fn queue(
        &self,
        input: SendInput,
        attachments: Vec<sc_chat::sc_chat_wire::proto::Attachment>,
    ) -> ChatResult<Message> {
        let content = Content::Post(compose_post(&input, attachments));
        self.queue_content(input.conversation_id, input.client_id, content)
    }

    fn queue_content(
        &self,
        conversation_id: ConvId,
        client_id: Option<Uuid>,
        content: Content,
    ) -> ChatResult<Message> {
        let store = self.store().ok_or(ChatError::NotReady)?;
        let message = Outbox::new(store).push(OutboxItem {
            client_id: client_id.unwrap_or_else(Uuid::new_v4),
            conversation_id,
            class: content.class(),
            target_seq: content.target(),
            envelope: envelope::encode(&content)?.encode_to_vec(),
            created_at: 0,
            attempts: 0,
            next_at: 0,
        })?;
        self.kick();
        Ok(message)
    }
}
