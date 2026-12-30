use std::sync::atomic::AtomicBool;

use sc_rpc::RpcError;

use crate::engine::{Import, code_str};
use crate::failure::{Failure, ImportFailureAction};
use crate::source::spotify_api::{self, SpotifyApi};
use crate::source::vk::{self, Vk};
use crate::source::ym::{Ym, clean_token};
use crate::types::{SpotifyLibrary, VkLibrary, YmLibrary};

fn map_library_error(failure: Failure, token_error_code: &str, label: &str) -> RpcError {
    tracing::warn!(code = ?failure.code, detail = %failure.detail, "[Import] {label} library failed");
    if failure.action == Some(ImportFailureAction::Reconnect) {
        return RpcError::new(token_error_code, failure.detail);
    }
    RpcError::new(code_str(failure.code), failure.detail)
}

impl Import {
    pub async fn ym_library(&self, token: Option<String>) -> Result<YmLibrary, RpcError> {
        let (epoch, remembered) = {
            let state = self.lock();
            (state.epoch, state.session_ym_token.clone())
        };
        let stored = match remembered {
            Some(token) => Some(token),
            None => self.vault_token().await,
        };
        let resolved = token
            .as_deref()
            .map(clean_token)
            .filter(|t| !t.is_empty())
            .or(stored)
            .ok_or_else(|| RpcError::new("ym_token_invalid", "missing yandex music token"))?;
        let cancel = AtomicBool::new(false);
        let lib = Ym {
            net: &self.0.net,
            base: &self.0.endpoints.yandex,
            retry_pause: self.0.timing.ym_retry_pause,
            token: Some(&resolved),
            cancel: &cancel,
        }
        .library()
        .await
        .map_err(|failure| {
            tracing::warn!(code = ?failure.code, detail = %failure.detail, "[Import] ym library failed");
            RpcError::new(code_str(failure.code), failure.detail)
        })?;
        let mut state = self.lock();
        if state.epoch == epoch {
            state.session_ym_token = Some(resolved);
        }
        Ok(lib)
    }

    pub async fn spotify_library(&self, token: Option<String>) -> Result<SpotifyLibrary, RpcError> {
        let (epoch, remembered) = {
            let state = self.lock();
            (state.epoch, state.session_spotify_token.clone())
        };
        let stored = match remembered {
            Some(token) => Some(token),
            None => self.load_provider_token("spotify").await,
        };
        let resolved = token
            .as_deref()
            .map(spotify_api::clean_token)
            .filter(|t| !t.is_empty())
            .or(stored)
            .ok_or_else(|| RpcError::new("spotify_token_invalid", "missing spotify token"))?;
        let cancel = AtomicBool::new(false);
        let lib = SpotifyApi {
            net: &self.0.net,
            base: &self.0.endpoints.spotify_api,
            retry_pause: self.0.timing.spotify_retry_pause,
            token: &resolved,
            cancel: &cancel,
        }
        .library()
        .await
        .map_err(|failure| map_library_error(failure, "spotify_token_invalid", "spotify"))?;
        let mut state = self.lock();
        if state.epoch == epoch {
            state.session_spotify_token = Some(resolved);
        }
        Ok(lib)
    }

    pub async fn vk_library(&self, token: Option<String>) -> Result<VkLibrary, RpcError> {
        let (epoch, remembered) = {
            let state = self.lock();
            (state.epoch, state.session_vk_token.clone())
        };
        let stored = match remembered {
            Some(token) => Some(token),
            None => self.load_provider_token("vk").await,
        };
        let resolved = token
            .as_deref()
            .map(vk::clean_token)
            .filter(|t| !t.is_empty())
            .or(stored)
            .ok_or_else(|| RpcError::new("vk_token_invalid", "missing vk token"))?;
        let cancel = AtomicBool::new(false);
        let lib = Vk {
            net: &self.0.net,
            base: &self.0.endpoints.vk,
            retry_pause: self.0.timing.vk_retry_pause,
            token: &resolved,
            cancel: &cancel,
        }
        .library()
        .await
        .map_err(|failure| map_library_error(failure, "vk_token_invalid", "vk"))?;
        let mut state = self.lock();
        if state.epoch == epoch {
            state.session_vk_token = Some(resolved);
        }
        Ok(lib)
    }
}
