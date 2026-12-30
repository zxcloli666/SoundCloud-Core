use crate::source::spotify_api;
use crate::source::vk;
use crate::source::ym::clean_token;
use crate::source::{Source, detect};
use crate::sync_types::{ImportSyncSource, ImportSyncTarget};
use crate::types::{ImportKind, ImportRequest};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TokenProvider {
    Yandex,
    Spotify,
    Vk,
    None,
}

pub(crate) fn token_provider(request: &ImportRequest) -> TokenProvider {
    match request {
        ImportRequest::YmLikes { .. } | ImportRequest::YmPlaylist { .. } => TokenProvider::Yandex,
        ImportRequest::SpotifyLikes { .. } | ImportRequest::SpotifyPlaylist { .. } => {
            TokenProvider::Spotify
        }
        ImportRequest::VkLikes { .. } | ImportRequest::VkPlaylist { .. } => TokenProvider::Vk,
        ImportRequest::Link { url, .. } => match detect(url) {
            Some(Source::Yandex(_)) => TokenProvider::Yandex,
            Some(Source::Spotify(_)) => TokenProvider::Spotify,
            Some(Source::YouTube(_)) | None => TokenProvider::None,
        },
        ImportRequest::Text { .. } => TokenProvider::None,
    }
}

fn clean_for_provider(provider: TokenProvider, raw: &str) -> String {
    match provider {
        TokenProvider::Spotify => spotify_api::clean_token(raw),
        TokenProvider::Vk => vk::clean_token(raw),
        TokenProvider::Yandex | TokenProvider::None => clean_token(raw),
    }
}

pub fn strip_token(request: &ImportRequest) -> ImportRequest {
    match request {
        ImportRequest::YmLikes { .. } => ImportRequest::YmLikes { token: None },
        ImportRequest::YmPlaylist {
            owner, playlist, ..
        } => ImportRequest::YmPlaylist {
            token: None,
            owner: owner.clone(),
            playlist: playlist.clone(),
        },
        ImportRequest::SpotifyLikes { .. } => ImportRequest::SpotifyLikes { token: None },
        ImportRequest::SpotifyPlaylist { playlist, .. } => ImportRequest::SpotifyPlaylist {
            token: None,
            playlist: playlist.clone(),
        },
        ImportRequest::VkLikes { .. } => ImportRequest::VkLikes { token: None },
        ImportRequest::VkPlaylist {
            owner_id,
            playlist_id,
            access_key,
            title,
            ..
        } => ImportRequest::VkPlaylist {
            token: None,
            owner_id: *owner_id,
            playlist_id: *playlist_id,
            access_key: access_key.clone(),
            title: title.clone(),
        },
        ImportRequest::Link { url, .. } => ImportRequest::Link {
            url: url.clone(),
            token: None,
        },
        ImportRequest::Text { text } => ImportRequest::Text { text: text.clone() },
    }
}

pub fn with_token(request: &ImportRequest, token: Option<&str>) -> ImportRequest {
    let provider = token_provider(request);
    let cleaned = token
        .map(|raw| clean_for_provider(provider, raw))
        .filter(|t| !t.is_empty());
    let Some(token) = cleaned else {
        return request.clone();
    };
    match request {
        ImportRequest::YmLikes { .. } => ImportRequest::YmLikes { token: Some(token) },
        ImportRequest::YmPlaylist {
            owner, playlist, ..
        } => ImportRequest::YmPlaylist {
            token: Some(token),
            owner: owner.clone(),
            playlist: playlist.clone(),
        },
        ImportRequest::SpotifyLikes { .. } => ImportRequest::SpotifyLikes { token: Some(token) },
        ImportRequest::SpotifyPlaylist { playlist, .. } => ImportRequest::SpotifyPlaylist {
            token: Some(token),
            playlist: playlist.clone(),
        },
        ImportRequest::VkLikes { .. } => ImportRequest::VkLikes { token: Some(token) },
        ImportRequest::VkPlaylist {
            owner_id,
            playlist_id,
            access_key,
            title,
            ..
        } => ImportRequest::VkPlaylist {
            token: Some(token),
            owner_id: *owner_id,
            playlist_id: *playlist_id,
            access_key: access_key.clone(),
            title: title.clone(),
        },
        ImportRequest::Link { url, .. } => ImportRequest::Link {
            url: url.clone(),
            token: Some(token),
        },
        ImportRequest::Text { text } => ImportRequest::Text { text: text.clone() },
    }
}

pub fn token_of(request: &ImportRequest) -> Option<String> {
    let raw = match request {
        ImportRequest::YmLikes { token }
        | ImportRequest::YmPlaylist { token, .. }
        | ImportRequest::SpotifyLikes { token }
        | ImportRequest::SpotifyPlaylist { token, .. }
        | ImportRequest::VkLikes { token }
        | ImportRequest::VkPlaylist { token, .. }
        | ImportRequest::Link { token, .. } => token.as_deref(),
        ImportRequest::Text { .. } => None,
    }?;
    let cleaned = clean_for_provider(token_provider(request), raw);
    (!cleaned.is_empty()).then_some(cleaned)
}

pub fn needs_token(request: &ImportRequest) -> bool {
    matches!(
        request,
        ImportRequest::YmLikes { .. } | ImportRequest::YmPlaylist { .. }
    )
}

pub fn uses_ym(request: &ImportRequest, kind: ImportKind) -> bool {
    needs_token(request) || kind == ImportKind::Yandex
}

pub fn sync_source_of(request: &ImportRequest, target: ImportSyncTarget) -> ImportSyncSource {
    ImportSyncSource {
        request: strip_token(request),
        target,
    }
}
