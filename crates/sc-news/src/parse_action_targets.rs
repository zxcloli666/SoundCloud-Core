use serde_json::{Map, Value};

use crate::catalog::{NewsPlayMedia, NewsStationTarget};
use crate::model::{NewsPage, NewsSettingsPlace};
use crate::rules::{
    NEWS_CLUSTERS, NEWS_LIBRARY_SECTIONS, is_entity_id, is_playlist_urn, is_track_urn, is_user_urn,
};

pub fn parse_play(obj: &Map<String, Value>) -> Option<NewsPlayMedia> {
    match obj.get("media")?.as_str()? {
        "track" => {
            let urn = obj.get("urn")?.as_str()?;
            is_track_urn(urn).then(|| NewsPlayMedia::Track {
                urn: urn.to_owned(),
            })
        }
        "playlist" => {
            let urn = obj.get("urn")?.as_str()?;
            if !is_playlist_urn(urn) {
                return None;
            }
            let shuffle = optional_bool(obj.get("shuffle"))?.unwrap_or(false);
            Some(NewsPlayMedia::Playlist {
                urn: urn.to_owned(),
                shuffle,
            })
        }
        "album" => {
            let album_id = obj.get("albumId")?.as_str()?;
            if !is_entity_id(album_id) {
                return None;
            }
            let shuffle = optional_bool(obj.get("shuffle"))?.unwrap_or(false);
            Some(NewsPlayMedia::Album {
                album_id: album_id.to_owned(),
                shuffle,
            })
        }
        "station" => {
            let raw = obj.get("station")?;
            let station = if raw.as_str() == Some("home") {
                NewsStationTarget::Home
            } else {
                let map = raw.as_object()?;
                if map.len() != 1 {
                    return None;
                }
                if let Some(v) = map.get("cluster") {
                    let c = v.as_str()?;
                    NEWS_CLUSTERS
                        .contains(&c)
                        .then(|| NewsStationTarget::Cluster(c.to_owned()))?
                } else if let Some(v) = map.get("similarUrn") {
                    let urn = v.as_str()?;
                    is_track_urn(urn).then(|| NewsStationTarget::SimilarUrn(urn.to_owned()))?
                } else {
                    let id = map.get("artistId")?.as_str()?;
                    is_entity_id(id).then(|| NewsStationTarget::ArtistId(id.to_owned()))?
                }
            };
            Some(NewsPlayMedia::Station { station })
        }
        _ => None,
    }
}

pub fn parse_page(raw: &str) -> Option<NewsPage> {
    match raw {
        "home" => Some(NewsPage::Home),
        "moments" => Some(NewsPage::Moments),
        "search" => Some(NewsPage::Search),
        "library" => Some(NewsPage::Library),
        "librarySection" => Some(NewsPage::LibrarySection),
        "offline" => Some(NewsPage::Offline),
        "discover" => Some(NewsPage::Discover),
        "recap" => Some(NewsPage::Recap),
        "chats" => Some(NewsPage::Chats),
        "settings" => Some(NewsPage::Settings),
        "track" => Some(NewsPage::Track),
        "playlist" => Some(NewsPage::Playlist),
        "user" => Some(NewsPage::User),
        "artist" => Some(NewsPage::Artist),
        "album" => Some(NewsPage::Album),
        _ => None,
    }
}

pub fn validate_page_param(page: NewsPage, param: Option<&str>) -> Option<()> {
    let ok = match page {
        NewsPage::LibrarySection => param.is_some_and(|p| NEWS_LIBRARY_SECTIONS.contains(&p)),
        NewsPage::Track => param.is_some_and(is_track_urn),
        NewsPage::Playlist => param.is_some_and(is_playlist_urn),
        NewsPage::User => param.is_some_and(is_user_urn),
        NewsPage::Artist | NewsPage::Album => param.is_some_and(is_entity_id),
        _ => param.is_none(),
    };
    ok.then_some(())
}

pub fn parse_setting(raw: &str) -> Option<NewsSettingsPlace> {
    match raw {
        "general" => Some(NewsSettingsPlace::General),
        "appearance" => Some(NewsSettingsPlace::Appearance),
        "audio" => Some(NewsSettingsPlace::Audio),
        "voice" => Some(NewsSettingsPlace::Voice),
        "chats" => Some(NewsSettingsPlace::Chats),
        "account" => Some(NewsSettingsPlace::Account),
        "advanced" => Some(NewsSettingsPlace::Advanced),
        "network" => Some(NewsSettingsPlace::Network),
        "integrations" => Some(NewsSettingsPlace::Integrations),
        "storage" => Some(NewsSettingsPlace::Storage),
        "video" => Some(NewsSettingsPlace::Video),
        "css" => Some(NewsSettingsPlace::Css),
        "about" => Some(NewsSettingsPlace::About),
        _ => None,
    }
}

fn optional_bool(value: Option<&Value>) -> Option<Option<bool>> {
    match value {
        None | Some(Value::Null) => Some(None),
        Some(v) => Some(Some(v.as_bool()?)),
    }
}
