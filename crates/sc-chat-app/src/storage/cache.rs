use sc_chat::ChatError;

use crate::chat::Chat;

impl Chat {
    pub(crate) async fn cache_size(&self) -> Result<u64, ChatError> {
        {
            let mut state = self.state();
            state.shelf.view.cache_loading = true;
            state.shelf.view.cache_error = None;
            self.publish_storage(&state);
        }
        let cache = self.0.media.cache().clone();
        let bytes = tokio::task::spawn_blocking(move || cache.size())
            .await
            .map_err(|_| ChatError::Store)?;
        let mut state = self.state();
        state.shelf.view.cache_loading = false;
        match bytes {
            Ok(bytes) => {
                state.shelf.view.cache_bytes = bytes;
                state.shelf.view.cache_error = None;
                self.publish_storage(&state);
                Ok(bytes)
            }
            Err(error) => {
                state.shelf.view.cache_error = Some(error.clone());
                self.publish_storage(&state);
                Err(error)
            }
        }
    }

    pub(crate) async fn cache_clear(&self) -> Result<u64, ChatError> {
        {
            let mut state = self.state();
            state.shelf.view.cache_clearing = true;
            state.shelf.view.cache_error = None;
            state.shelf.view.cache_freed = None;
            self.publish_storage(&state);
        }
        let cache = self.0.media.cache().clone();
        let cleared = tokio::task::spawn_blocking(move || {
            let freed = cache.clear()?;
            let left = cache.size().unwrap_or(0);
            Ok::<_, ChatError>((freed, left))
        })
        .await
        .map_err(|_| ChatError::Store)?;
        let mut state = self.state();
        state.shelf.view.cache_clearing = false;
        match cleared {
            Ok((freed, left)) => {
                self.0.media.downloads().states().clear();
                state.shelf.view.cache_bytes = left;
                state.shelf.view.cache_freed = Some(freed);
                state.shelf.view.cache_error = None;
                self.publish_storage(&state);
                Ok(freed)
            }
            Err(error) => {
                state.shelf.view.cache_error = Some(error.clone());
                self.publish_storage(&state);
                Err(error)
            }
        }
    }
}
