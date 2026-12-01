use std::sync::Arc;

use sc_chat::sc_chat_wire::proto::Attachment;
use sc_chat::{ChatError, ChatResult, ConvId};
use uuid::Uuid;

use super::engine::Downloads;
use super::{Fetched, MediaKey, Part, Variant, open};

impl Downloads {
    pub async fn load(self: &Arc<Self>, key: &MediaKey) -> ChatResult<Fetched> {
        let key = *key;
        match key.variant {
            Variant::UploadThumb => self.upload(key, Part::Thumb).await,
            Variant::UploadImage => self.upload(key, Part::Image).await,
            Variant::UploadMotion => self.upload(key, Part::Motion).await,
            Variant::Placeholder => match self.attachment(&key).await? {
                Some(attachment) => Ok(open::placeholder(attachment.thumbhash).await),
                None => Ok(self.unknown(&key)),
            },
            Variant::Thumb => self.remote(key, Part::Thumb).await,
            Variant::Image => self.remote(key, Part::Image).await,
            Variant::Motion => self.remote(key, Part::Motion).await,
        }
    }

    async fn remote(self: &Arc<Self>, key: MediaKey, part: Part) -> ChatResult<Fetched> {
        match self.attachment(&key).await? {
            Some(attachment) => {
                self.fetch(key.conversation_id, key.media_id, attachment, part)
                    .await
            }
            None => Ok(self.unknown(&key)),
        }
    }

    fn unknown(&self, key: &MediaKey) -> Fetched {
        self.tell(key.conversation_id, key.media_id, Fetched::Lost)
    }

    pub(super) async fn attachment(&self, key: &MediaKey) -> ChatResult<Option<Attachment>> {
        let (conversation_id, media_id) = (key.conversation_id, key.media_id);
        let store = self.chat.store().ok_or(ChatError::NotReady)?;
        tokio::task::spawn_blocking(move || store.attachment(conversation_id, media_id))
            .await
            .map_err(|_| ChatError::Internal)?
    }
}

impl Downloads {
    pub async fn original_of(
        self: &Arc<Self>,
        conversation_id: ConvId,
        media_id: Uuid,
    ) -> ChatResult<Vec<u8>> {
        let key = MediaKey {
            conversation_id,
            media_id,
            variant: Variant::Image,
        };
        let attachment = self.attachment(&key).await?;
        self.original(conversation_id, media_id, attachment).await
    }
}
