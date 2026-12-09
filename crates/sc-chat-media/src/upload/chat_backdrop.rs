use std::future::Future;

use sc_chat::store::{MediaUpload, Store};
use sc_chat::{
    BackdropChange, ChatError, ChatResult, ConvId, ConversationKind, MediaKind, MediaUploadView,
    RoomBackdrop, UserId,
};
use uuid::Uuid;

use super::engine::Uploads;
use super::single::{Single, remove_pending};

impl Uploads {
    pub async fn chat_backdrop(
        &self,
        conversation_id: ConvId,
        original: impl Future<Output = ChatResult<Vec<u8>>>,
    ) -> ChatResult<Option<MediaUploadView>> {
        self.plain_chat(conversation_id).await?;
        let turn = self.turns.take(conversation_id);
        let prepared = tokio::select! {
            biased;
            () = self.turns.passed(conversation_id, turn) => return Ok(None),
            prepared = self.prepared_backdrop(original) => prepared?,
        };
        self.enqueue_single(Single {
            conversation_id,
            kind: MediaKind::Backdrop,
            image: prepared.image,
            attachment: prepared.attachment,
            turn: Some(turn),
        })
        .await
    }

    pub async fn set_chat_backdrop(
        &self,
        conversation_id: ConvId,
        preset: Option<String>,
    ) -> ChatResult<()> {
        self.plain_chat(conversation_id).await?;
        self.turns.take(conversation_id);
        let albums = self.albums.lock().await;
        let removed = self
            .blocking(move |store| remove_pending(store, conversation_id, MediaKind::Backdrop))
            .await?;
        let set = match preset {
            Some(id) => self.chat.set_backdrop_preset(conversation_id, id).await,
            None => {
                self.chat
                    .set_backdrop(conversation_id, BackdropChange::Clear)
                    .await
            }
        };
        drop(albums);
        self.dropped(removed).await;
        set?;
        Ok(())
    }

    pub async fn reuse_chat_backdrop(
        &self,
        conversation_id: ConvId,
        source: ConvId,
        media_id: Uuid,
    ) -> ChatResult<()> {
        self.plain_chat(conversation_id).await?;
        let account = self.chat.account();
        let own = self
            .blocking(move |store| own_backdrop(store, conversation_id, source, media_id, account))
            .await?;
        if !own {
            return Err(ChatError::MediaMissing {
                ids: vec![media_id],
            });
        }
        self.turns.take(conversation_id);
        let albums = self.albums.lock().await;
        let removed = self
            .blocking(move |store| remove_pending(store, conversation_id, MediaKind::Backdrop))
            .await?;
        let change = BackdropChange::Reuse { source, media_id };
        let set = self.chat.set_backdrop(conversation_id, change).await;
        drop(albums);
        self.dropped(removed).await;
        set?;
        Ok(())
    }

    pub(super) async fn chat_backdrop_committed(
        &self,
        upload: &MediaUpload,
    ) -> ChatResult<Vec<MediaUpload>> {
        let (id, album, conversation_id) = (upload.id, upload.album, upload.conversation_id);
        let _albums = self.albums.lock().await;
        if self
            .blocking(move |store| store.upload(id))
            .await?
            .is_none()
        {
            return Ok(Vec::new());
        }
        let change = BackdropChange::Set { upload_id: id };
        self.chat.set_backdrop(conversation_id, change).await?;
        self.blocking(move |store| store.remove_album_uploads(album))
            .await
    }

    async fn plain_chat(&self, conversation_id: ConvId) -> ChatResult<()> {
        match self.kind_of(conversation_id).await? {
            ConversationKind::Room | ConversationKind::Unknown => Err(ChatError::Invalid),
            _ => Ok(()),
        }
    }
}

fn own_backdrop(
    store: &Store,
    target: ConvId,
    source: ConvId,
    media_id: Uuid,
    account: Option<UserId>,
) -> ChatResult<bool> {
    let (Some(account), Some(to), Some(from)) = (
        account,
        store.conversation(target)?,
        store.conversation(source)?,
    ) else {
        return Ok(false);
    };
    let shown = RoomBackdrop::Image { media_id };
    let mine = from
        .backdrop
        .is_some_and(|backdrop| backdrop.by == account && backdrop.look == shown);
    Ok(mine && shares_media(to.kind) && shares_media(from.kind))
}

fn shares_media(kind: ConversationKind) -> bool {
    matches!(
        kind,
        ConversationKind::Direct | ConversationKind::Group | ConversationKind::Saved
    )
}
