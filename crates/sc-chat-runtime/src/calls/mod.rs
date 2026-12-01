mod compose;
mod config;
mod conversations;
mod convert;
mod devices;
mod log;
mod members;
mod meta;
mod outbox;
mod people;
mod public;
mod reads;
mod rooms;
mod safety;
mod snapshot;

use sc_chat::{ChatError, ChatResult};

use crate::{Core, Inner};

pub use compose::{check_text, compose_post, mentions};
pub(crate) use convert::bare;
pub use log::{PublicLog, PublicLogEntry};

impl Inner {
    pub(crate) async fn blocking<T, F>(&self, work: F) -> ChatResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&Core) -> ChatResult<T> + Send + 'static,
    {
        let core = self.core().ok_or(ChatError::NotReady)?;
        self.rt
            .spawn_blocking(move || work(&core))
            .await
            .map_err(|_| ChatError::Internal)?
    }
}
