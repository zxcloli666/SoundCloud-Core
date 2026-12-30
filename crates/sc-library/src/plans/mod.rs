mod discovery;

use std::time::Duration;

use crate::keys::{ItemKind, ListKey, segment, word};

const SHORT: Duration = Duration::from_secs(2 * 60);
const MEDIUM: Duration = Duration::from_secs(5 * 60);
const MINUTE: Duration = Duration::from_secs(60);
const TRACK: Duration = Duration::from_secs(30);
const COVER: Duration = Duration::from_secs(30 * 60);
const TIMED_PAGES: usize = 6;
const ARTIST_LIMIT: usize = 80;
const ARTIST_RECENT_LIMIT: usize = 200;
const ARTIST_SNIPPETS_LIMIT: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Paging {
    Pages(usize),
    PageSized(usize),
    First(usize),
    Cursor(usize),
    Offset(usize),
    Single,
    Idle,
    Catalog(usize, usize),
    Wave(usize),
    Seeds(usize),
    Own,
}

#[derive(Clone, Debug)]
pub(crate) struct Plan {
    pub path: String,
    pub paging: Paging,
    pub kind: ItemKind,
    pub stale: Option<Duration>,
    pub all: Option<usize>,
    pub popular: bool,
    pub timed: bool,
    pub copies: bool,
    pub query: Vec<(&'static str, String)>,
    pub search: bool,
    pub timeout: Option<Duration>,
}

impl ListKey {
    pub(crate) fn plan(&self) -> Plan {
        let mut plan = self.route();
        plan.all = match self {
            Self::PlaylistTracks { .. } | Self::UserPopular { .. } => Some(usize::MAX),
            Self::TimedComments { .. } => Some(TIMED_PAGES),
            _ => None,
        };
        plan.popular = matches!(self, Self::UserPopular { .. });
        plan.timed = matches!(self, Self::TimedComments { .. });
        plan.copies = matches!(self, Self::PlaylistTracks { .. });
        plan
    }

    fn route(&self) -> Plan {
        use ItemKind::{Comment, History, Page, Playlist, Track, Urn, User, UserExtra};
        use Paging::{Cursor, First, Offset, Pages, Single};
        let zero = Some(Duration::ZERO);
        match self {
            Self::Likes => of("/me/likes/tracks".into(), Pages(200), Track, None),
            Self::LikedPlaylists => of("/me/likes/playlists".into(), Pages(30), Playlist, None),
            Self::MyPlaylists => of("/me/playlists".into(), Pages(30), Playlist, Some(MEDIUM)),
            Self::Followings => of("/me/followings".into(), Pages(30), User, None),
            Self::FollowingTracks => of(
                "/me/followings/tracks".into(),
                First(20),
                Track,
                Some(SHORT),
            ),
            Self::Dislikes => of("/dislikes".into(), Cursor(50), Track, zero),
            Self::Superlikes => of("/superlikes".into(), Cursor(50), Track, zero),
            Self::History => of("/history".into(), Offset(50), History, zero),
            Self::Featured => of("/featured".into(), Single, Track, Some(MEDIUM)),
            Self::Track { urn } => of(at("/tracks", urn, ""), Single, Track, Some(TRACK)),
            Self::User { urn } => of(at("/users", urn, ""), Single, User, None),
            Self::UserExtra { urn } => of(at("/users", urn, ""), Single, UserExtra, Some(MEDIUM)),
            Self::Playlist { urn } => of(at("/playlists", urn, ""), Single, Playlist, Some(MEDIUM)),
            Self::PlaylistTracks { urn } => {
                of(at("/playlists", urn, "/tracks"), Pages(200), Track, None)
            }
            Self::UserTracks { urn } => {
                of(at("/users", urn, "/tracks"), Pages(30), Track, Some(MEDIUM))
            }
            Self::UserPopular { urn } => of(at("/users", urn, "/tracks"), Pages(100), Track, None),
            Self::UserPlaylists { urn } => {
                of(at("/users", urn, "/playlists"), Pages(30), Playlist, None)
            }
            Self::UserLikes { urn } => {
                of(at("/users", urn, "/likes/tracks"), Pages(30), Track, None)
            }
            Self::UserFollowings { urn } => {
                of(at("/users", urn, "/followings"), Pages(30), User, None)
            }
            Self::UserFollowers { urn } => of(
                at("/users", urn, "/followers"),
                Pages(30),
                User,
                Some(SHORT),
            ),
            Self::Favoriters { urn } => of(
                at("/tracks", urn, "/favoriters"),
                First(12),
                User,
                Some(SHORT),
            ),
            Self::Comments { urn } => of(
                at("/tracks", urn, "/comments"),
                Pages(20),
                Comment,
                Some(SHORT),
            ),
            Self::TimedComments { urn } => of(
                at("/tracks", urn, "/comments"),
                Pages(50),
                Comment,
                Some(SHORT),
            ),
            Self::PlaylistsWith { urn } => of(at("/me/playlists/with", urn, ""), Single, Urn, zero),
            Self::PlaylistHead { urn } => of(
                at("/playlists", urn, "/tracks"),
                First(1),
                Track,
                Some(COVER),
            ),
            Self::UserAura { urn } => of(at("/users", urn, "/aura"), Single, Page, Some(MEDIUM)),
            Self::Artist { id } => of(at("/artists", id, ""), Single, Track, Some(MINUTE)),
            Self::ArtistTracks { id, role, sort } => {
                let limit = match sort {
                    crate::keys::TracksSort::Recent => ARTIST_RECENT_LIMIT,
                    crate::keys::TracksSort::Popular => ARTIST_LIMIT,
                };
                let mut plan = of(
                    at("/artists", id, "/tracks"),
                    Pages(limit),
                    Track,
                    Some(TRACK),
                );
                plan.query.push(("role", word(role)));
                plan.query.push(("sort", word(sort)));
                plan
            }
            Self::ArtistSnippets { id, sort } => {
                let mut plan = of(
                    at("/artists", id, "/snippets"),
                    Paging::PageSized(ARTIST_SNIPPETS_LIMIT),
                    Track,
                    Some(TRACK),
                );
                plan.query.push(("sort", word(sort)));
                plan
            }
            Self::ArtistCovers { id } => of(
                at("/artists", id, "/covers"),
                Pages(ARTIST_LIMIT),
                Track,
                Some(TRACK),
            ),
            Self::ArtistAlbums { id } => {
                of(at("/artists", id, "/albums"), Single, Page, Some(SHORT))
            }
            Self::ArtistStar { id } => of(at("/artists", id, "/star"), Single, Page, Some(MEDIUM)),
            Self::Album { id } => of(at("/albums", id, ""), Single, Track, Some(MINUTE)),
            Self::Stats { period, offset } => {
                let path = format!("/history/stats?period={}&utcOffset={offset}", word(period));
                of(path, Single, Page, Some(MINUTE))
            }
            _ => self.discovery(),
        }
    }
}

pub(crate) fn at(base: &str, urn: &str, rest: &str) -> String {
    format!("{base}/{}{rest}", segment(urn))
}

pub(crate) fn of(path: String, paging: Paging, kind: ItemKind, stale: Option<Duration>) -> Plan {
    Plan {
        path,
        paging,
        kind,
        stale,
        all: None,
        popular: false,
        timed: false,
        copies: false,
        query: Vec::new(),
        search: false,
        timeout: None,
    }
}
