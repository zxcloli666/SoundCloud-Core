use sc_chat::{
    ChatResult, ConversationSummary, Embed, RoomModeration, RoomPreview, RoomSettingsPatch,
};

use crate::Runtime;

impl Runtime {
    pub async fn room_chat(&self, code: &str) -> ChatResult<ConversationSummary> {
        let core = self.ready()?;
        let opened = self.inner.api.room_chat(code).await?;
        core.sync
            .adopt_room(opened.conversation_id, code, opened.from_seq)
            .await
    }

    pub async fn room_preview(&self, code: &str) -> ChatResult<RoomPreview> {
        Ok(RoomPreview::from(&self.inner.api.room_preview(code).await?))
    }

    pub async fn room_moderate(&self, code: &str, action: RoomModeration) -> ChatResult<()> {
        self.inner.api.room_moderate(code, &action).await
    }

    pub async fn room_settings(&self, code: &str, patch: RoomSettingsPatch) -> ChatResult<()> {
        self.inner.api.room_settings(code, &patch).await.map(|_| ())
    }

    pub async fn room_suggest(&self, code: &str, track: Embed) -> ChatResult<()> {
        self.inner.api.room_suggest(code, &track).await
    }
}
