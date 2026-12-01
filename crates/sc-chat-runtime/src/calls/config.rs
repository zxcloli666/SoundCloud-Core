use sc_chat::{ChatConfig, ChatResult};

use crate::{Runtime, config_of};

impl Runtime {
    pub async fn fetch_config(&self) -> ChatResult<ChatConfig> {
        match self.inner.api.config().await {
            Ok(view) => Ok(config_of(view)),
            Err(error) => self.config().ok_or(error),
        }
    }
}
