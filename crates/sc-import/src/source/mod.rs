pub mod spotify;
pub mod text;
pub mod vk_text;
pub mod ym;
pub mod ym_link;
pub mod youtube;
mod youtube_page;
pub mod youtube_ref;
pub mod youtube_title;

use std::sync::atomic::AtomicBool;

use sc_net::Net;

use crate::config::{Endpoints, Timing};
use crate::failure::{Failure, ImportFailureCode};
use crate::types::{ImportRequest, ImportSourceKind};

pub type OnRead<'a> = &'a (dyn Fn(usize, usize) + Send + Sync);
pub type Cancel = AtomicBool;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtTrack {
    pub artist: String,
    pub title: String,
    pub duration_ms: Option<u64>,
}

impl ExtTrack {
    pub fn label(&self) -> String {
        match (self.artist.is_empty(), self.title.is_empty()) {
            (false, false) => format!("{} - {}", self.artist, self.title),
            (true, _) => self.title.clone(),
            (_, true) => self.artist.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtList {
    pub title: String,
    pub tracks: Vec<ExtTrack>,
    pub partial: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Source {
    Spotify(spotify::SpotifyRef),
    Yandex(ym_link::YmRef),
    YouTube(youtube_ref::YtRef),
}

impl Source {
    pub fn kind(&self) -> ImportSourceKind {
        match self {
            Source::Spotify(_) => ImportSourceKind::Spotify,
            Source::Yandex(_) => ImportSourceKind::Yandex,
            Source::YouTube(_) => ImportSourceKind::Youtube,
        }
    }
}

pub fn parse_url(input: &str) -> Option<url::Url> {
    let raw = input.trim();
    if raw.contains(char::is_whitespace) {
        return None;
    }
    let full = if raw.contains("://") {
        raw.to_string()
    } else {
        format!("https://{raw}")
    };
    url::Url::parse(&full).ok()
}

pub fn detect(input: &str) -> Option<Source> {
    youtube_ref::parse(input)
        .map(Source::YouTube)
        .or_else(|| spotify::parse(input).map(Source::Spotify))
        .or_else(|| ym_link::parse(input).map(Source::Yandex))
}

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
            let cleaned = token.as_deref().map(ym::clean_token).unwrap_or_default();
            if cleaned.is_empty() {
                return Err(Failure::new(
                    ImportFailureCode::YmTokenInvalid,
                    "missing yandex music token",
                ));
            }
            ym::Ym {
                net,
                base: &endpoints.yandex,
                retry_pause: timing.ym_retry_pause,
                token: Some(&cleaned),
                cancel,
            }
            .likes(on_read)
            .await
        }
        ImportRequest::YmPlaylist {
            token,
            owner,
            playlist,
        } => {
            let cleaned = token.as_deref().map(ym::clean_token).unwrap_or_default();
            if cleaned.is_empty() {
                return Err(Failure::new(
                    ImportFailureCode::YmTokenInvalid,
                    "missing yandex music token",
                ));
            }
            let source = ym_link::YmRef::UserPlaylist {
                owner: owner.clone(),
                kind: playlist.clone(),
            };
            ym::Ym {
                net,
                base: &endpoints.yandex,
                retry_pause: timing.ym_retry_pause,
                token: Some(&cleaned),
                cancel,
            }
            .fetch(&source, on_read)
            .await
        }
        ImportRequest::Text { text } => text::parse(text),
        ImportRequest::Link { url, token } => {
            let source =
                detect(url).ok_or_else(|| Failure::new(ImportFailureCode::BadLink, url.clone()))?;
            match source {
                Source::Spotify(source) => {
                    spotify::fetch(
                        net,
                        &endpoints.spotify,
                        timing.spotify_retry_pause,
                        &source,
                        cancel,
                    )
                    .await
                }
                Source::YouTube(source) => {
                    youtube::fetch(net, &endpoints.youtube, &source, cancel, on_read).await
                }
                Source::Yandex(source) => {
                    let cleaned = token
                        .as_deref()
                        .map(ym::clean_token)
                        .filter(|token| !token.is_empty());
                    ym::Ym {
                        net,
                        base: &endpoints.yandex,
                        retry_pause: timing.ym_retry_pause,
                        token: cleaned.as_deref(),
                        cancel,
                    }
                    .fetch(&source, on_read)
                    .await
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(input: &str) -> Option<ImportSourceKind> {
        detect(input).map(|source| source.kind())
    }

    #[test]
    fn links_pick_their_source() {
        assert_eq!(
            kind("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=1"),
            Some(ImportSourceKind::Spotify)
        );
        assert_eq!(
            kind("spotify:album:4aawyAB9vmqN3uQ7FjRGTy"),
            Some(ImportSourceKind::Spotify)
        );
        assert_eq!(
            kind("https://music.yandex.ru/album/123/track/456"),
            Some(ImportSourceKind::Yandex)
        );
        assert_eq!(
            kind("https://www.youtube.com/playlist?list=PLrAXtmErZgOeiKm4sgNOknGvNjby9efdf"),
            Some(ImportSourceKind::Youtube)
        );
        assert_eq!(
            kind("https://youtu.be/dQw4w9WgXcQ"),
            Some(ImportSourceKind::Youtube)
        );
        assert_eq!(kind("Artist - Title"), None);
        assert_eq!(kind("https://example.com/x"), None);
    }
}
