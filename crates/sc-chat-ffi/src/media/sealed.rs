use sc_chat::api::wire::{
    DeleteAnswer, MediaSelection, MediaUsage, MinePage, RestoreAnswer, UrlsAnswer,
};
use sc_chat::media::{self, queue};
use sc_chat::{ChatError, ChatResult, ConvId, MediaConfig, MineQuery};
use uuid::Uuid;

use super::Media;
use crate::types::{MediaInfo, OpenedMedia};

impl Media {
    pub fn media_config(&self) -> MediaConfig {
        self.rt
            .config()
            .map(|config| config.media)
            .unwrap_or_default()
    }

    pub async fn media_urls(
        &self,
        conversation_id: Option<ConvId>,
        ids: Vec<Uuid>,
    ) -> ChatResult<UrlsAnswer> {
        self.rt.ready()?;
        queue::urls(self.rt.api(), conversation_id, &ids).await
    }

    pub async fn media_info(
        &self,
        conversation_id: ConvId,
        media_id: Uuid,
    ) -> ChatResult<Option<MediaInfo>> {
        self.rt
            .blocking(move |core| {
                Ok(core
                    .store
                    .attachment(conversation_id, media_id)?
                    .as_ref()
                    .and_then(MediaInfo::of))
            })
            .await
    }

    pub async fn open_image(
        &self,
        conversation_id: ConvId,
        media_id: Uuid,
        ciphertext: Vec<u8>,
    ) -> ChatResult<OpenedMedia> {
        let worker = self.worker.clone();
        self.rt
            .blocking(move |core| {
                let attachment = core
                    .store
                    .attachment(conversation_id, media_id)?
                    .ok_or(ChatError::NotFound)?;
                Ok(media::open_image(&worker, &ciphertext, &attachment)?.into())
            })
            .await
    }

    pub async fn open_thumb(
        &self,
        conversation_id: ConvId,
        media_id: Uuid,
        ciphertext: Vec<u8>,
    ) -> ChatResult<OpenedMedia> {
        let worker = self.worker.clone();
        self.rt
            .blocking(move |core| {
                let attachment = core
                    .store
                    .attachment(conversation_id, media_id)?
                    .ok_or(ChatError::NotFound)?;
                let thumb = attachment.thumb.as_ref().ok_or(ChatError::NotFound)?;
                Ok(media::open_thumb(&worker, &ciphertext, thumb)?.into())
            })
            .await
    }

    pub async fn media_usage(&self) -> ChatResult<MediaUsage> {
        self.rt.ready()?;
        self.rt.api().media_usage().await
    }

    pub async fn media_mine(&self, query: MineQuery) -> ChatResult<MinePage> {
        self.rt.ready()?;
        self.rt.api().media_mine(&query).await
    }

    pub async fn delete_media(&self, selection: MediaSelection) -> ChatResult<DeleteAnswer> {
        self.rt.ready()?;
        self.rt.api().delete_media(&selection).await
    }

    pub async fn restore_media(&self, selection: MediaSelection) -> ChatResult<RestoreAnswer> {
        self.rt.ready()?;
        self.rt.api().restore_media(&selection).await
    }
}
