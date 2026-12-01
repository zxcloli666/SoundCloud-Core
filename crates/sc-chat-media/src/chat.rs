use std::sync::Arc;

use sc_chat::media::{ALBUM_MAX, ROOM_ALBUM_MAX};
use sc_chat::store::Store;
use sc_chat::{
    AvatarChange, BackdropChange, ChatResult, ConvId, Message, SendInput, UserId, async_trait,
};
use sc_chat_runtime::Runtime;
use uuid::Uuid;

#[async_trait]
pub trait Chat: Send + Sync {
    fn store(&self) -> Option<Arc<Store>>;
    fn account(&self) -> Option<UserId>;
    fn album_max(&self, room: bool) -> usize;
    fn kick(&self);
    async fn send(&self, input: SendInput) -> ChatResult<Message>;
    async fn send_album(&self, input: SendInput, album: Uuid) -> ChatResult<Message>;
    async fn set_group_avatar(
        &self,
        conversation_id: ConvId,
        change: AvatarChange,
    ) -> ChatResult<Message>;
    async fn set_backdrop(
        &self,
        conversation_id: ConvId,
        change: BackdropChange,
    ) -> ChatResult<Option<Message>>;
    async fn set_backdrop_preset(
        &self,
        conversation_id: ConvId,
        preset_id: String,
    ) -> ChatResult<Option<Message>>;
}

#[async_trait]
impl Chat for Runtime {
    fn store(&self) -> Option<Arc<Store>> {
        Some(self.core()?.store.clone())
    }

    fn account(&self) -> Option<UserId> {
        self.status().borrow().chat.user_id.clone()
    }

    fn album_max(&self, room: bool) -> usize {
        let limits = self.config().map(|config| config.media.limits);
        let (all, rooms) = limits.map_or((0, 0), |limits| {
            (limits.album_max as usize, limits.room_album_max as usize)
        });
        match room {
            true if rooms > 0 => rooms.min(ROOM_ALBUM_MAX),
            true => ROOM_ALBUM_MAX,
            false if all > 0 => all.min(ALBUM_MAX),
            false => ALBUM_MAX,
        }
    }

    fn kick(&self) {
        Runtime::kick(self);
    }

    async fn send(&self, input: SendInput) -> ChatResult<Message> {
        Runtime::send(self, input).await
    }

    async fn send_album(&self, input: SendInput, album: Uuid) -> ChatResult<Message> {
        Runtime::send_album(self, input, album).await
    }

    async fn set_group_avatar(
        &self,
        conversation_id: ConvId,
        change: AvatarChange,
    ) -> ChatResult<Message> {
        Runtime::set_group_avatar(self, conversation_id, change).await
    }

    async fn set_backdrop(
        &self,
        conversation_id: ConvId,
        change: BackdropChange,
    ) -> ChatResult<Option<Message>> {
        Runtime::set_backdrop(self, conversation_id, change).await
    }

    async fn set_backdrop_preset(
        &self,
        conversation_id: ConvId,
        preset_id: String,
    ) -> ChatResult<Option<Message>> {
        Runtime::set_backdrop_preset(self, conversation_id, preset_id).await
    }
}
