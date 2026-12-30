use sc_net::Net;

use crate::config::{Endpoints, Timing};
use crate::failure::{Failure, ImportFailureCode};
use crate::types::ImportRequest;

use super::{
    Cancel, ExtList, OnRead, Source, detect, spotify, spotify_api, text, vk, ym, ym_link, youtube,
};

pub(crate) async fn read(
    net: &Net,
    endpoints: &Endpoints,
    timing: &Timing,
    request: &ImportRequest,
    cancel: &Cancel,
    on_read: OnRead<'_>,
) -> Result<ExtList, Failure> {
    match request {
        ImportRequest::YmLikes { token } => {
            let cleaned = require_ym_token(token.as_deref())?;
            Box::pin(ym_client(net, endpoints, timing, Some(&cleaned), cancel).likes(on_read)).await
        }
        ImportRequest::YmPlaylist {
            token,
            owner,
            playlist,
        } => {
            let cleaned = require_ym_token(token.as_deref())?;
            let source = ym_link::YmRef::UserPlaylist {
                owner: owner.clone(),
                kind: playlist.clone(),
            };
            Box::pin(
                ym_client(net, endpoints, timing, Some(&cleaned), cancel).fetch(&source, on_read),
            )
            .await
        }
        ImportRequest::SpotifyLikes { token } => {
            let cleaned = require_spotify_token(token.as_deref())?;
            Box::pin(spotify_client(net, endpoints, timing, &cleaned, cancel).likes(on_read)).await
        }
        ImportRequest::SpotifyPlaylist { token, playlist } => {
            let cleaned = require_spotify_token(token.as_deref())?;
            Box::pin(
                spotify_client(net, endpoints, timing, &cleaned, cancel)
                    .playlist(playlist, on_read),
            )
            .await
        }
        ImportRequest::VkLikes { token } => {
            let cleaned = require_vk_token(token.as_deref())?;
            Box::pin(vk_client(net, endpoints, timing, &cleaned, cancel).likes(on_read)).await
        }
        ImportRequest::VkPlaylist {
            token,
            owner_id,
            playlist_id,
            access_key,
            title,
        } => {
            let cleaned = require_vk_token(token.as_deref())?;
            Box::pin(
                vk_client(net, endpoints, timing, &cleaned, cancel).playlist(
                    *owner_id,
                    *playlist_id,
                    access_key.as_deref(),
                    title.as_deref(),
                    on_read,
                ),
            )
            .await
        }
        ImportRequest::Text { text } => text::parse(text),
        ImportRequest::Link { url, token } => {
            Box::pin(read_link(
                net,
                endpoints,
                timing,
                url,
                token.as_deref(),
                cancel,
                on_read,
            ))
            .await
        }
    }
}

async fn read_link(
    net: &Net,
    endpoints: &Endpoints,
    timing: &Timing,
    url: &str,
    token: Option<&str>,
    cancel: &Cancel,
    on_read: OnRead<'_>,
) -> Result<ExtList, Failure> {
    let source =
        detect(url).ok_or_else(|| Failure::new(ImportFailureCode::BadLink, url.to_string()))?;
    match source {
        Source::Spotify(source) => {
            let cleaned = token
                .map(spotify_api::clean_token)
                .filter(|t| !t.is_empty());
            match cleaned {
                Some(tok) => {
                    Box::pin(
                        spotify_client(net, endpoints, timing, &tok, cancel)
                            .fetch(&source, on_read),
                    )
                    .await
                }
                None => {
                    Box::pin(spotify::fetch(
                        net,
                        &endpoints.spotify,
                        timing.spotify_retry_pause,
                        &source,
                        cancel,
                    ))
                    .await
                }
            }
        }
        Source::YouTube(source) => {
            Box::pin(youtube::fetch(
                net,
                &endpoints.youtube,
                &source,
                cancel,
                on_read,
            ))
            .await
        }
        Source::Yandex(source) => {
            let cleaned = token.map(ym::clean_token).filter(|t| !t.is_empty());
            Box::pin(
                ym_client(net, endpoints, timing, cleaned.as_deref(), cancel)
                    .fetch(&source, on_read),
            )
            .await
        }
    }
}

fn require_ym_token(raw: Option<&str>) -> Result<String, Failure> {
    let cleaned = raw.map(ym::clean_token).unwrap_or_default();
    if cleaned.is_empty() {
        return Err(Failure::new(
            ImportFailureCode::YmTokenInvalid,
            "missing yandex music token",
        ));
    }
    Ok(cleaned)
}

fn require_spotify_token(raw: Option<&str>) -> Result<String, Failure> {
    let cleaned = raw.map(spotify_api::clean_token).unwrap_or_default();
    if cleaned.is_empty() {
        return Err(Failure::token_invalid(401, "missing spotify token"));
    }
    Ok(cleaned)
}

fn require_vk_token(raw: Option<&str>) -> Result<String, Failure> {
    let cleaned = raw.map(vk::clean_token).unwrap_or_default();
    if cleaned.is_empty() {
        return Err(Failure::token_invalid(401, "missing vk token"));
    }
    Ok(cleaned)
}

fn ym_client<'a>(
    net: &'a Net,
    endpoints: &'a Endpoints,
    timing: &'a Timing,
    token: Option<&'a str>,
    cancel: &'a Cancel,
) -> ym::Ym<'a> {
    ym::Ym {
        net,
        base: &endpoints.yandex,
        retry_pause: timing.ym_retry_pause,
        token,
        cancel,
    }
}

fn spotify_client<'a>(
    net: &'a Net,
    endpoints: &'a Endpoints,
    timing: &'a Timing,
    token: &'a str,
    cancel: &'a Cancel,
) -> spotify_api::SpotifyApi<'a> {
    spotify_api::SpotifyApi {
        net,
        base: &endpoints.spotify_api,
        retry_pause: timing.spotify_retry_pause,
        token,
        cancel,
    }
}

fn vk_client<'a>(
    net: &'a Net,
    endpoints: &'a Endpoints,
    timing: &'a Timing,
    token: &'a str,
    cancel: &'a Cancel,
) -> vk::Vk<'a> {
    vk::Vk {
        net,
        base: &endpoints.vk,
        retry_pause: timing.vk_retry_pause,
        token,
        cancel,
    }
}
