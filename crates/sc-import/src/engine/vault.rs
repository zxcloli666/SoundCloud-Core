use super::Import;
use crate::source::ym::clean_token;
use crate::sync_plan::{token_of, with_token};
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
        if let Some(given) = token_of(request) {
            self.lock().session_ym_token = Some(given.clone());
            return with_token(request, Some(&given));
        }
        let remembered = self.lock().session_ym_token.clone();
        let fallback = match remembered {
            Some(token) => Some(token),
            None => self.vault_token().await,
        };
        with_token(request, fallback.as_deref())
    }
}
