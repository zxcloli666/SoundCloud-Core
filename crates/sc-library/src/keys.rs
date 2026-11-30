use std::time::Duration;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const LIST_FAMILY: &str = "list:";

const SHORT: Duration = Duration::from_secs(2 * 60);
const MEDIUM: Duration = Duration::from_secs(5 * 60);
const TRACK: Duration = Duration::from_secs(30);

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
    Track { urn: String },
    User { urn: String },
    UserExtra { urn: String },
    Playlist { urn: String },
    PlaylistTracks { urn: String },
    UserTracks { urn: String },
    UserPopular { urn: String },
    UserPlaylists { urn: String },
    UserLikes { urn: String },
    UserFollowings { urn: String },
    UserFollowers { urn: String },
    Favoriters { urn: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ItemKind {
    Track,
    User,
    Playlist,
    History,
    UserExtra,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Paging {
    Pages(usize),
    First(usize),
    Cursor(usize),
    Offset(usize),
    Single,
}

#[derive(Clone, Debug)]
pub(crate) struct Plan {
    pub path: String,
    pub paging: Paging,
    pub kind: ItemKind,
    pub stale: Option<Duration>,
    pub all: bool,
    pub popular: bool,
}

impl ListKey {
    pub fn id(&self) -> String {
        match self.urn() {
            Some(urn) => format!("{}:{urn}", self.name()),
            None => self.name().to_string(),
        }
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
            | Self::Favoriters { urn } => Some(urn),
            _ => None,
        }
    }

    fn name(&self) -> &'static str {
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
        }
    }

    pub(crate) fn plan(&self) -> Plan {
        let at = |base: &str, urn: &str, rest: &str| format!("{base}/{}{rest}", segment(urn));
        let (path, paging, kind, stale) = match self {
            Self::Likes => (
                "/me/likes/tracks".into(),
                Paging::Pages(50),
                ItemKind::Track,
                None,
            ),
            Self::LikedPlaylists => (
                "/me/likes/playlists".into(),
                Paging::Pages(30),
                ItemKind::Playlist,
                None,
            ),
            Self::MyPlaylists => (
                "/me/playlists".into(),
                Paging::Pages(30),
                ItemKind::Playlist,
                None,
            ),
            Self::Followings => (
                "/me/followings".into(),
                Paging::Pages(30),
                ItemKind::User,
                None,
            ),
            Self::FollowingTracks => (
                "/me/followings/tracks".into(),
                Paging::First(20),
                ItemKind::Track,
                Some(SHORT),
            ),
            Self::Dislikes => (
                "/dislikes".into(),
                Paging::Cursor(50),
                ItemKind::Track,
                Some(Duration::ZERO),
            ),
            Self::Superlikes => (
                "/superlikes".into(),
                Paging::Cursor(50),
                ItemKind::Track,
                Some(Duration::ZERO),
            ),
            Self::History => (
                "/history".into(),
                Paging::Offset(50),
                ItemKind::History,
                Some(Duration::ZERO),
            ),
            Self::Featured => (
                "/featured".into(),
                Paging::Single,
                ItemKind::Track,
                Some(MEDIUM),
            ),
            Self::Track { urn } => (
                at("/tracks", urn, ""),
                Paging::Single,
                ItemKind::Track,
                Some(TRACK),
            ),
            Self::User { urn } => (at("/users", urn, ""), Paging::Single, ItemKind::User, None),
            Self::UserExtra { urn } => (
                at("/users", urn, ""),
                Paging::Single,
                ItemKind::UserExtra,
                Some(MEDIUM),
            ),
            Self::Playlist { urn } => (
                at("/playlists", urn, ""),
                Paging::Single,
                ItemKind::Playlist,
                None,
            ),
            Self::PlaylistTracks { urn } => (
                at("/playlists", urn, "/tracks"),
                Paging::Pages(200),
                ItemKind::Track,
                None,
            ),
            Self::UserTracks { urn } => (
                at("/users", urn, "/tracks"),
                Paging::Pages(30),
                ItemKind::Track,
                Some(MEDIUM),
            ),
            Self::UserPopular { urn } => (
                at("/users", urn, "/tracks"),
                Paging::Pages(100),
                ItemKind::Track,
                None,
            ),
            Self::UserPlaylists { urn } => (
                at("/users", urn, "/playlists"),
                Paging::Pages(30),
                ItemKind::Playlist,
                None,
            ),
            Self::UserLikes { urn } => (
                at("/users", urn, "/likes/tracks"),
                Paging::Pages(30),
                ItemKind::Track,
                None,
            ),
            Self::UserFollowings { urn } => (
                at("/users", urn, "/followings"),
                Paging::Pages(30),
                ItemKind::User,
                None,
            ),
            Self::UserFollowers { urn } => (
                at("/users", urn, "/followers"),
                Paging::Pages(30),
                ItemKind::User,
                Some(SHORT),
            ),
            Self::Favoriters { urn } => (
                at("/tracks", urn, "/favoriters"),
                Paging::First(12),
                ItemKind::User,
                Some(SHORT),
            ),
        };
        Plan {
            path,
            paging,
            kind,
            stale,
            all: matches!(self, Self::PlaylistTracks { .. } | Self::UserPopular { .. }),
            popular: matches!(self, Self::UserPopular { .. }),
        }
    }
}

pub(crate) fn segment(value: &str) -> String {
    utf8_percent_encode(value, COMPONENT).to_string()
}
