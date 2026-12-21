use sc_model::{Comment, Playlist, Track, UserProfile, WebProfile};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::keys::ItemKind;
use crate::pages::{CatalogAlbum, CatalogArtist};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct HistoryEntry {
    pub id: String,
    #[serde(alias = "trackUrn")]
    pub track_urn: String,
    #[serde(default)]
    pub title: String,
    #[serde(default, alias = "artistName")]
    pub artist_name: String,
    #[serde(alias = "artistUrn")]
    pub artist_urn: Option<String>,
    #[serde(alias = "artworkUrl")]
    pub artwork_url: Option<String>,
    #[serde(default)]
    pub duration: u64,
    #[serde(default, alias = "playedAt")]
    pub played_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct UserExtra {
    pub web_profiles: Option<Vec<WebProfile>>,
    pub premium: Option<bool>,
    pub star_since: Option<i64>,
}

#[derive(Clone, Debug)]
pub(crate) enum Item {
    Track(Box<Track>),
    User(Box<UserProfile>),
    Playlist(Box<Playlist>),
    History(HistoryEntry),
    Extra(String, UserExtra),
    Comment(Box<Comment>),
    Urn(String),
    CatalogArtist(Box<CatalogArtist>),
    CatalogAlbum(Box<CatalogAlbum>),
}

impl Item {
    pub fn id(&self) -> &str {
        match self {
            Self::Track(track) => &track.urn,
            Self::User(user) => &user.user.urn,
            Self::Playlist(playlist) => &playlist.urn,
            Self::History(entry) => &entry.id,
            Self::Extra(urn, _) => urn,
            Self::Comment(comment) => &comment.urn,
            Self::Urn(urn) => urn,
            Self::CatalogArtist(artist) => &artist.id,
            Self::CatalogAlbum(album) => &album.id,
        }
    }

    pub fn kind(&self) -> ItemKind {
        match self {
            Self::Track(_) => ItemKind::Track,
            Self::User(_) => ItemKind::User,
            Self::Playlist(_) => ItemKind::Playlist,
            Self::History(_) => ItemKind::History,
            Self::Extra(..) => ItemKind::UserExtra,
            Self::Comment(_) => ItemKind::Comment,
            Self::Urn(_) => ItemKind::Urn,
            Self::CatalogArtist(_) => ItemKind::CatalogArtist,
            Self::CatalogAlbum(_) => ItemKind::CatalogAlbum,
        }
    }
}

pub(crate) fn parse(kind: ItemKind, value: Value) -> Option<Item> {
    match kind {
        ItemKind::Track => decode(value).map(|track| Item::Track(Box::new(track))),
        ItemKind::User => decode(value).map(|user| Item::User(Box::new(user))),
        ItemKind::Playlist => decode(value).map(|playlist| Item::Playlist(Box::new(playlist))),
        ItemKind::History => decode::<HistoryEntry>(value)
            .filter(|entry| !entry.track_urn.is_empty())
            .map(Item::History),
        ItemKind::Comment => decode(value).map(|comment| Item::Comment(Box::new(comment))),
        ItemKind::Urn => value.as_str().map(|urn| Item::Urn(urn.to_string())),
        ItemKind::CatalogArtist => {
            decode(value).map(|artist| Item::CatalogArtist(Box::new(artist)))
        }
        ItemKind::CatalogAlbum => decode(value).map(|album| Item::CatalogAlbum(Box::new(album))),
        ItemKind::UserExtra | ItemKind::Page => None,
    }
}

pub(crate) fn parse_all(kind: ItemKind, values: Vec<Value>) -> Vec<Item> {
    values
        .into_iter()
        .filter_map(|value| parse(kind, value))
        .collect()
}

fn decode<T: DeserializeOwned>(value: Value) -> Option<T> {
    match serde_json::from_value(value) {
        Ok(item) => Some(item),
        Err(error) => {
            tracing::debug!("[Library] skipping an item that does not parse: {error}");
            None
        }
    }
}
