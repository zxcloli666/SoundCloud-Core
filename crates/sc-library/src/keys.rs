use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const LIST_FAMILY: &str = "list:";

const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(tag = "list", rename_all = "camelCase")]
pub enum ListKey {
    Likes,
    LikedPlaylists,
    MyPlaylists,
    Followings,
    FollowingTracks,
    Dislikes,
    Superlikes,
    History,
    Featured,
    Track {
        urn: String,
    },
    User {
        urn: String,
    },
    UserExtra {
        urn: String,
    },
    Playlist {
        urn: String,
    },
    PlaylistTracks {
        urn: String,
    },
    UserTracks {
        urn: String,
    },
    UserPopular {
        urn: String,
    },
    UserPlaylists {
        urn: String,
    },
    UserLikes {
        urn: String,
    },
    UserFollowings {
        urn: String,
    },
    UserFollowers {
        urn: String,
    },
    Favoriters {
        urn: String,
    },
    Comments {
        urn: String,
    },
    TimedComments {
        urn: String,
    },
    PlaylistsWith {
        urn: String,
    },
    PlaylistHead {
        urn: String,
    },
    UserAura {
        urn: String,
    },
    Artist {
        id: String,
    },
    ArtistTracks {
        id: String,
        role: ArtistRole,
        sort: TracksSort,
    },
    ArtistCovers {
        id: String,
    },
    ArtistAlbums {
        id: String,
    },
    ArtistStar {
        id: String,
    },
    Album {
        id: String,
    },
    Stats {
        period: StatsPeriod,
        offset: i32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ArtistRole {
    Primary,
    Featured,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum TracksSort {
    Popular,
    Recent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum StatsPeriod {
    Week,
    Month,
    Year,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ItemKind {
    Track,
    User,
    Playlist,
    History,
    UserExtra,
    Comment,
    Urn,
    Page,
}

impl ListKey {
    pub fn id(&self) -> String {
        let mut parts = vec![self.name().to_string()];
        parts.extend(self.args());
        parts.join(":")
    }

    pub fn family_key(&self) -> String {
        format!("{LIST_FAMILY}{}", self.id())
    }

    pub fn urn(&self) -> Option<&str> {
        match self {
            Self::Track { urn }
            | Self::User { urn }
            | Self::UserExtra { urn }
            | Self::Playlist { urn }
            | Self::PlaylistTracks { urn }
            | Self::UserTracks { urn }
            | Self::UserPopular { urn }
            | Self::UserPlaylists { urn }
            | Self::UserLikes { urn }
            | Self::UserFollowings { urn }
            | Self::UserFollowers { urn }
            | Self::Favoriters { urn }
            | Self::Comments { urn }
            | Self::TimedComments { urn }
            | Self::PlaylistsWith { urn }
            | Self::PlaylistHead { urn }
            | Self::UserAura { urn } => Some(urn),
            _ => None,
        }
    }

    fn args(&self) -> Vec<String> {
        if let Some(urn) = self.urn() {
            return vec![urn.to_string()];
        }
        match self {
            Self::Artist { id }
            | Self::ArtistCovers { id }
            | Self::ArtistAlbums { id }
            | Self::ArtistStar { id }
            | Self::Album { id } => vec![id.clone()],
            Self::ArtistTracks { id, role, sort } => {
                vec![id.clone(), word(role), word(sort)]
            }
            Self::Stats { period, offset } => vec![word(period), offset.to_string()],
            _ => Vec::new(),
        }
    }

    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Likes => "likes",
            Self::LikedPlaylists => "liked_playlists",
            Self::MyPlaylists => "my_playlists",
            Self::Followings => "followings",
            Self::FollowingTracks => "following_tracks",
            Self::Dislikes => "dislikes",
            Self::Superlikes => "superlikes",
            Self::History => "history",
            Self::Featured => "featured",
            Self::Track { .. } => "track",
            Self::User { .. } => "user",
            Self::UserExtra { .. } => "user_extra",
            Self::Playlist { .. } => "playlist",
            Self::PlaylistTracks { .. } => "playlist_tracks",
            Self::UserTracks { .. } => "user_tracks",
            Self::UserPopular { .. } => "user_popular",
            Self::UserPlaylists { .. } => "user_playlists",
            Self::UserLikes { .. } => "user_likes",
            Self::UserFollowings { .. } => "user_followings",
            Self::UserFollowers { .. } => "user_followers",
            Self::Favoriters { .. } => "favoriters",
            Self::Comments { .. } => "comments",
            Self::TimedComments { .. } => "timed_comments",
            Self::PlaylistsWith { .. } => "playlists_with",
            Self::PlaylistHead { .. } => "playlist_head",
            Self::UserAura { .. } => "user_aura",
            Self::Artist { .. } => "artist",
            Self::ArtistTracks { .. } => "artist_tracks",
            Self::ArtistCovers { .. } => "artist_covers",
            Self::ArtistAlbums { .. } => "artist_albums",
            Self::ArtistStar { .. } => "artist_star",
            Self::Album { .. } => "album",
            Self::Stats { .. } => "stats",
        }
    }
}

pub(crate) fn word(value: &impl Serialize) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

pub(crate) fn segment(value: &str) -> String {
    utf8_percent_encode(value, COMPONENT).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_id_names_the_list_and_its_arguments() {
        let tracks = ListKey::ArtistTracks {
            id: "a1".into(),
            role: ArtistRole::Featured,
            sort: TracksSort::Recent,
        };
        assert_eq!(tracks.id(), "artist_tracks:a1:featured:recent");
        let stats = ListKey::Stats {
            period: StatsPeriod::Month,
            offset: -180,
        };
        assert_eq!(stats.family_key(), "list:stats:month:-180");
        let comments = ListKey::Comments {
            urn: "soundcloud:tracks:1".into(),
        };
        assert_eq!(comments.id(), "comments:soundcloud:tracks:1");
        assert_eq!(ListKey::Likes.id(), "likes");
    }
}
