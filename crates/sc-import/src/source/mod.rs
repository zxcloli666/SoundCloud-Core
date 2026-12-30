mod read;
pub mod spotify;
pub mod spotify_api;
mod spotify_embed;
mod spotify_parse;
pub mod text;
pub mod vk;
mod vk_parse;
pub mod vk_text;
pub mod ym;
pub mod ym_link;
pub mod youtube;
mod youtube_page;
pub mod youtube_ref;
pub mod youtube_title;

use std::sync::atomic::AtomicBool;

use crate::types::ImportSourceKind;

pub(crate) use read::read;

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
