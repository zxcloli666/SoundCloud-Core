use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImportRequest {
    YmLikes {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        token: Option<String>,
    },
    YmPlaylist {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        token: Option<String>,
        owner: String,
        playlist: String,
    },
    SpotifyLikes {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        token: Option<String>,
    },
    SpotifyPlaylist {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        token: Option<String>,
        playlist: String,
    },
    VkLikes {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        token: Option<String>,
    },
    VkPlaylist {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        token: Option<String>,
        #[ts(type = "number")]
        #[serde(alias = "ownerId")]
        owner_id: i64,
        #[ts(type = "number")]
        #[serde(alias = "playlistId")]
        playlist_id: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        #[serde(alias = "accessKey")]
        access_key: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        title: Option<String>,
    },
    Link {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        token: Option<String>,
    },
    Text {
        text: String,
    },
}

impl fmt::Debug for ImportRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::YmLikes { token } => f
                .debug_struct("YmLikes")
                .field("has_token", &token.is_some())
                .finish(),
            Self::YmPlaylist {
                token,
                owner,
                playlist,
            } => f
                .debug_struct("YmPlaylist")
                .field("has_token", &token.is_some())
                .field("owner", owner)
                .field("playlist", playlist)
                .finish(),
            Self::SpotifyLikes { token } => f
                .debug_struct("SpotifyLikes")
                .field("has_token", &token.is_some())
                .finish(),
            Self::SpotifyPlaylist { token, playlist } => f
                .debug_struct("SpotifyPlaylist")
                .field("has_token", &token.is_some())
                .field("playlist", playlist)
                .finish(),
            Self::VkLikes { token } => f
                .debug_struct("VkLikes")
                .field("has_token", &token.is_some())
                .finish(),
            Self::VkPlaylist {
                token,
                owner_id,
                playlist_id,
                access_key,
                title,
            } => f
                .debug_struct("VkPlaylist")
                .field("has_token", &token.is_some())
                .field("owner_id", owner_id)
                .field("playlist_id", playlist_id)
                .field("has_access_key", &access_key.is_some())
                .field("title", title)
                .finish(),
            Self::Link { url, token } => f
                .debug_struct("Link")
                .field("url", url)
                .field("has_token", &token.is_some())
                .finish(),
            Self::Text { text } => f.debug_struct("Text").field("len", &text.len()).finish(),
        }
    }
}
