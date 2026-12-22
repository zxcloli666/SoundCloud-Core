use sc_chat::media::{self, PreparedAvatar};
use sc_chat::store::MediaUpload;
use sc_chat::{
    AvatarChange, ChatError, ChatResult, ConvId, ConversationKind, MediaKind, MediaUploadView,
    is_star_chat,
};
use uuid::Uuid;

use super::attach::Source;
use super::engine::Uploads;
use super::prepare::{checked_source, read_source};
use super::single::Single;

impl Uploads {
    pub async fn avatar(
        &self,
        conversation_id: ConvId,
        source: Source,
    ) -> ChatResult<MediaUploadView> {
        if is_star_chat(conversation_id)
            || self.kind_of(conversation_id).await? != ConversationKind::Group
        {
            return Err(ChatError::Invalid);
        }
        let bytes = match source {
            Source::Path(path) => read_source(&path).await?,
            Source::Data { bytes, .. } => checked_source(bytes)?,
        };
        let prepared: PreparedAvatar = self
            .prepare
            .run(move || media::prepare_avatar(&bytes))
            .await?;
        self.enqueue_single(Single {
            conversation_id,
            kind: MediaKind::Avatar,
            image: prepared.image,
            attachment: prepared.attachment,
            turn: None,
        })
        .await?
        .ok_or(ChatError::Internal)
    }

    pub(super) async fn avatar_committed(&self, upload: &MediaUpload) {
        let (id, album, conversation_id) = (upload.id, upload.album, upload.conversation_id);
        let albums = self.albums.lock().await;
        let applied = self.apply_avatar(id, album, conversation_id).await;
        drop(albums);
        self.applied(upload, applied).await;
    }

    async fn apply_avatar(
        &self,
        id: Uuid,
        album: Uuid,
        conversation_id: ConvId,
    ) -> ChatResult<Vec<MediaUpload>> {
        let change = AvatarChange::Set { upload_id: id };
        self.chat.set_group_avatar(conversation_id, change).await?;
        self.blocking(move |store| store.remove_album_uploads(album))
            .await
    }
}
