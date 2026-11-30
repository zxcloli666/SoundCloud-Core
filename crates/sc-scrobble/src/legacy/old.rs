use serde::Deserialize;

use crate::stored::{Accounts, LastfmAccount, ListenbrainzAccount, Profile, Queue, Scrobble};

#[derive(Deserialize)]
pub struct OldScrobble {
    artist: String,
    title: String,
    timestamp: i64,
    duration_secs: Option<u32>,
    url: Option<String>,
}

#[derive(Deserialize)]
pub struct OldProfile {
    name: String,
    url: Option<String>,
    image: Option<String>,
    playcount: Option<u64>,
    since: Option<i64>,
}

#[derive(Deserialize)]
pub struct OldLastfm {
    key: String,
    profile: OldProfile,
}

#[derive(Deserialize)]
pub struct OldListenbrainz {
    token: String,
    profile: OldProfile,
}

#[derive(Default, Deserialize)]
pub struct OldAccounts {
    lastfm: Option<OldLastfm>,
    listenbrainz: Option<OldListenbrainz>,
}

#[derive(Default, Deserialize)]
pub struct OldQueue {
    #[serde(default)]
    lastfm: Vec<OldScrobble>,
    #[serde(default)]
    listenbrainz: Vec<OldScrobble>,
}

impl From<OldScrobble> for Scrobble {
    fn from(old: OldScrobble) -> Self {
        Self {
            artist: old.artist,
            title: old.title,
            timestamp: old.timestamp,
            duration_secs: old.duration_secs,
            url: old.url,
        }
    }
}

impl From<OldProfile> for Profile {
    fn from(old: OldProfile) -> Self {
        Self {
            name: old.name,
            url: old.url,
            image: old.image,
            playcount: old.playcount,
            since: old.since,
        }
    }
}

impl From<OldAccounts> for Accounts {
    fn from(old: OldAccounts) -> Self {
        Self {
            lastfm: old.lastfm.map(|account| LastfmAccount {
                key: account.key,
                profile: account.profile.into(),
            }),
            listenbrainz: old.listenbrainz.map(|account| ListenbrainzAccount {
                token: account.token,
                profile: account.profile.into(),
            }),
        }
    }
}

impl From<OldQueue> for Queue {
    fn from(old: OldQueue) -> Self {
        Self {
            lastfm: old.lastfm.into_iter().map(Into::into).collect(),
            listenbrainz: old.listenbrainz.into_iter().map(Into::into).collect(),
        }
    }
}
