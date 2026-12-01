use sc_app::Response;
use sc_chat::{ChatError, ConvId};
use sc_chat_media::{Fetched, MediaKey, Variant};
use uuid::Uuid;

use crate::chat::Chat;

const NO_STORE: &str = "no-store";

impl Chat {
    pub(crate) fn know_media(&self, media_id: Uuid, conversation_id: ConvId) {
        self.state().media.insert(media_id, conversation_id);
    }

    pub(crate) async fn serve_media(&self, media_id: Uuid, variant: Variant) -> Response {
        if self.0.runtime.core().is_none() {
            return refused(503);
        }
        let known = self.state().media.get(&media_id).copied();
        let Some(conversation_id) = known else {
            return refused(404);
        };
        let key = MediaKey {
            conversation_id,
            media_id,
            variant,
        };
        answer(self.0.media.downloads().load(&key).await)
    }
}

fn answer(loaded: Result<Fetched, ChatError>) -> Response {
    match loaded {
        Ok(Fetched::Image(picture)) => {
            Response::bytes(picture.mime, picture.bytes).header("cache-control", NO_STORE)
        }
        Ok(Fetched::Deleted) => refused(410),
        Ok(Fetched::Lost) | Err(ChatError::NotFound) => refused(404),
        Err(ChatError::Invalid) => refused(400),
        Err(
            ChatError::NotReady
            | ChatError::Store
            | ChatError::Keychain
            | ChatError::KeychainDenied
            | ChatError::ReloginRequired
            | ChatError::DeviceRevoked
            | ChatError::Disabled,
        ) => refused(503),
        Err(_) => refused(502),
    }
}

pub(crate) fn refused(status: u16) -> Response {
    Response::new(status).header("cache-control", NO_STORE)
}
