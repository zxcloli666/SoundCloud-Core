use sc_chat::api::wire::{MyChange, NewConversation};
use sc_chat::envelope::Content;
use sc_chat::{
    ChatError, ChatResult, ConvId, ConversationKind, ConversationMeta, ConversationPatch,
    ConversationSummary, CoreEvent, CreateConversation, DeleteScope, Events, GoneEvent,
    is_disappearing_ttl, is_star_chat,
};

use crate::Runtime;

impl Runtime {
    pub async fn create(&self, input: CreateConversation) -> ChatResult<ConversationSummary> {
        let core = self.ready()?;
        let body = NewConversation {
            kind: input.kind,
            members: input.members,
            meta_ct: None,
            meta_epoch: None,
        };
        let view = self.inner.api.create_conversation(&body).await?;
        let summary = core.sync.adopt(&view).await?;
        let title = input.title.filter(|title| !title.trim().is_empty());
        if let (ConversationKind::Group, Some(title)) = (input.kind, title) {
            let meta = ConversationMeta {
                title,
                ..ConversationMeta::default()
            };
            self.queue(view.id, None, Content::Meta(Box::new(meta)))
                .await?;
        }
        Ok(summary)
    }

    pub async fn update(
        &self,
        conversation_id: ConvId,
        patch: ConversationPatch,
    ) -> ChatResult<ConversationSummary> {
        if is_star_chat(conversation_id)
            && (patch.meta.is_some()
                || patch.avatar.is_some()
                || patch
                    .me
                    .as_ref()
                    .is_some_and(|mine| mine.archived == Some(true)))
        {
            return Err(ChatError::Invalid);
        }
        if patch.meta.is_some() || patch.avatar.is_some() {
            let next = patch.clone();
            let meta = self
                .inner
                .blocking(move |core| core.store.next_meta(conversation_id, &next))
                .await?;
            self.queue(conversation_id, None, Content::Meta(Box::new(meta)))
                .await?;
        }
        match patch.me {
            Some(mine) => {
                let view = self
                    .inner
                    .api
                    .update_me(conversation_id, &MyChange::from(&mine))
                    .await?;
                self.ready()?.sync.adopt(&view).await
            }
            None => self.refresh_conversation(conversation_id).await,
        }
    }

    pub async fn delete_conversation(
        &self,
        conversation_id: ConvId,
        scope: DeleteScope,
    ) -> ChatResult<()> {
        if is_star_chat(conversation_id) {
            return Err(ChatError::Invalid);
        }
        self.inner
            .api
            .delete_conversation(conversation_id, scope)
            .await?;
        self.forget_conversation(conversation_id).await
    }

    pub async fn set_ttl(
        &self,
        conversation_id: ConvId,
        ttl_s: Option<u32>,
    ) -> ChatResult<ConversationSummary> {
        if is_star_chat(conversation_id) || ttl_s.is_some_and(|ttl| !is_disappearing_ttl(ttl)) {
            return Err(ChatError::Invalid);
        }
        let core = self.ready()?;
        self.inner.api.set_ttl(conversation_id, ttl_s).await?;
        core.sync.kick();
        core.sync.refresh_conversation(conversation_id).await
    }

    pub async fn accept(&self, conversation_id: ConvId) -> ChatResult<ConversationSummary> {
        if is_star_chat(conversation_id) {
            return Err(ChatError::Invalid);
        }
        self.inner.api.accept(conversation_id).await?;
        self.refresh_conversation(conversation_id).await
    }

    pub async fn decline(&self, conversation_id: ConvId) -> ChatResult<()> {
        if is_star_chat(conversation_id) {
            return Err(ChatError::Invalid);
        }
        self.inner.api.decline(conversation_id).await?;
        self.forget_conversation(conversation_id).await
    }

    pub async fn refresh_conversation(
        &self,
        conversation_id: ConvId,
    ) -> ChatResult<ConversationSummary> {
        self.ready()?
            .sync
            .refresh_conversation(conversation_id)
            .await
    }

    async fn forget_conversation(&self, conversation_id: ConvId) -> ChatResult<()> {
        self.inner
            .blocking(move |core| {
                core.store.purge_conversations(&[conversation_id])?;
                core.sync.load_tally()
            })
            .await?;
        self.inner.tap.emit(CoreEvent::Gone(GoneEvent {
            conversations: vec![conversation_id],
            messages: Vec::new(),
        }));
        Ok(())
    }
}
