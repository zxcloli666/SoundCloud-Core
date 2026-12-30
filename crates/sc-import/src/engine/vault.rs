use super::Import;
use crate::source::spotify_api;
use crate::source::vk;
use crate::source::ym::clean_token;
use crate::sync_plan::{TokenProvider, token_of, token_provider, with_token};
use crate::types::ImportRequest;

impl Import {
    pub(crate) async fn load_token(&self, account: String) -> Option<String> {
        if account.is_empty() {
            return None;
        }
        let vault = self.0.vault.clone();
        match tokio::task::spawn_blocking(move || vault.load(&account)).await {
            Ok(Ok(Some(raw))) => Some(clean_token(&raw)).filter(|token| !token.is_empty()),
            Ok(Ok(None)) => None,
            Ok(Err(error)) => {
                tracing::warn!("[Import] reading the token vault failed: {error}");
                None
            }
            Err(error) => {
                tracing::warn!("[Import] reading the token vault stopped: {error}");
                None
            }
        }
    }

    pub(crate) async fn vault_token(&self) -> Option<String> {
        let owner = self.lock().owner.clone();
        self.load_token(owner).await
    }

    pub(crate) async fn load_provider_token(&self, prefix: &str) -> Option<String> {
        let owner = self.lock().owner.clone();
        if owner.is_empty() {
            return None;
        }
        let key = format!("{prefix}:{owner}");
        let vault = self.0.vault.clone();
        let raw = match tokio::task::spawn_blocking(move || vault.load(&key)).await {
            Ok(Ok(Some(raw))) => raw,
            Ok(Ok(None)) => return None,
            Ok(Err(error)) => {
                tracing::warn!("[Import] reading the token vault failed: {error}");
                return None;
            }
            Err(error) => {
                tracing::warn!("[Import] reading the token vault stopped: {error}");
                return None;
            }
        };
        let cleaned = match prefix {
            "spotify" => spotify_api::clean_token(&raw),
            "vk" => vk::clean_token(&raw),
            _ => clean_token(&raw),
        };
        (!cleaned.is_empty()).then_some(cleaned)
    }

    pub(crate) async fn save_vault_token(&self, raw: &str) -> bool {
        let cleaned = clean_token(raw);
        let (owner, epoch) = {
            let state = self.lock();
            (state.owner.clone(), state.epoch)
        };
        if cleaned.is_empty() || owner.is_empty() {
            return false;
        }
        let vault = self.0.vault.clone();
        let saved = tokio::task::spawn_blocking(move || vault.save(&owner, &cleaned)).await;
        match saved {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                tracing::warn!("[Import] saving the token to the vault failed: {error}");
                return false;
            }
            Err(error) => {
                tracing::warn!("[Import] saving the token to the vault stopped: {error}");
                return false;
            }
        }
        let mut state = self.lock();
        if state.epoch == epoch {
            state.ym_connected = true;
            self.publish_sync_with(&state);
        }
        true
    }

    pub(crate) async fn clear_vault_token(&self) {
        let (owner, epoch) = {
            let state = self.lock();
            (state.owner.clone(), state.epoch)
        };
        if owner.is_empty() {
            return;
        }
        let vault = self.0.vault.clone();
        match tokio::task::spawn_blocking(move || vault.clear(&owner)).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!("[Import] clearing the token vault failed: {error}"),
            Err(error) => tracing::warn!("[Import] clearing the token vault stopped: {error}"),
        }
        let mut state = self.lock();
        if state.epoch == epoch {
            state.ym_connected = false;
            self.publish_sync_with(&state);
        }
    }

    pub(crate) async fn resolve_request_token(&self, request: &ImportRequest) -> ImportRequest {
        let provider = token_provider(request);
        if provider == TokenProvider::None {
            return request.clone();
        }
        if let Some(given) = token_of(request) {
            let mut state = self.lock();
            match provider {
                TokenProvider::Yandex => state.session_ym_token = Some(given.clone()),
                TokenProvider::Spotify => state.session_spotify_token = Some(given.clone()),
                TokenProvider::Vk => state.session_vk_token = Some(given.clone()),
                TokenProvider::None => {}
            }
            return with_token(request, Some(&given));
        }
        let remembered = {
            let state = self.lock();
            match provider {
                TokenProvider::Yandex => state.session_ym_token.clone(),
                TokenProvider::Spotify => state.session_spotify_token.clone(),
                TokenProvider::Vk => state.session_vk_token.clone(),
                TokenProvider::None => None,
            }
        };
        let fallback = match remembered {
            Some(token) => Some(token),
            None => match provider {
                TokenProvider::Yandex => self.vault_token().await,
                TokenProvider::Spotify => self.load_provider_token("spotify").await,
                TokenProvider::Vk => self.load_provider_token("vk").await,
                TokenProvider::None => None,
            },
        };
        with_token(request, fallback.as_deref())
    }
}
