use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::status::Service;

const QUEUE_LIMIT: usize = 3000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct Scrobble {
    pub artist: String,
    pub title: String,
    #[ts(type = "number")]
    pub timestamp: i64,
    #[serde(alias = "durationSecs")]
    pub duration_secs: Option<u32>,
    pub url: Option<String>,
}

impl Scrobble {
    pub fn cleaned(mut self) -> Option<Self> {
        self.artist = self.artist.trim().to_owned();
        self.title = self.title.trim().to_owned();
        (!self.artist.is_empty() && !self.title.is_empty()).then_some(self)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(rename = "ScrobbleProfile")]
pub struct Profile {
    pub name: String,
    pub url: Option<String>,
    pub image: Option<String>,
    #[ts(type = "number | null")]
    pub playcount: Option<u64>,
    #[ts(type = "number | null")]
    pub since: Option<i64>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct LastfmAccount {
    pub key: String,
    pub profile: Profile,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ListenbrainzAccount {
    pub token: String,
    pub profile: Profile,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Accounts {
    pub lastfm: Option<LastfmAccount>,
    pub listenbrainz: Option<ListenbrainzAccount>,
}

impl Accounts {
    pub fn forget(&mut self, service: Service) {
        match service {
            Service::Lastfm => self.lastfm = None,
            Service::Listenbrainz => self.listenbrainz = None,
        }
    }

    pub fn profile(&self, service: Service) -> Option<&Profile> {
        match service {
            Service::Lastfm => self.lastfm.as_ref().map(|account| &account.profile),
            Service::Listenbrainz => self.listenbrainz.as_ref().map(|account| &account.profile),
        }
    }

    pub fn set_profile(&mut self, service: Service, profile: Profile) {
        match service {
            Service::Lastfm => {
                if let Some(account) = self.lastfm.as_mut() {
                    account.profile = profile;
                }
            }
            Service::Listenbrainz => {
                if let Some(account) = self.listenbrainz.as_mut() {
                    account.profile = profile;
                }
            }
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Queue {
    #[serde(default)]
    pub lastfm: Vec<Scrobble>,
    #[serde(default)]
    pub listenbrainz: Vec<Scrobble>,
}

impl Queue {
    pub fn list(&self, service: Service) -> &[Scrobble] {
        match service {
            Service::Lastfm => &self.lastfm,
            Service::Listenbrainz => &self.listenbrainz,
        }
    }

    pub fn list_mut(&mut self, service: Service) -> &mut Vec<Scrobble> {
        match service {
            Service::Lastfm => &mut self.lastfm,
            Service::Listenbrainz => &mut self.listenbrainz,
        }
    }

    pub fn push(&mut self, service: Service, item: Scrobble) {
        let list = self.list_mut(service);
        list.push(item);
        if list.len() > QUEUE_LIMIT {
            let excess = list.len() - QUEUE_LIMIT;
            list.drain(..excess);
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Stored {
    #[serde(default)]
    pub accounts: Accounts,
    #[serde(default)]
    pub queue: Queue,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(timestamp: i64) -> Scrobble {
        Scrobble {
            artist: "a".into(),
            title: "t".into(),
            timestamp,
            duration_secs: None,
            url: None,
        }
    }

    #[test]
    fn queue_keeps_newest_when_full() {
        let mut queue = Queue::default();
        for ts in 0..(QUEUE_LIMIT as i64 + 5) {
            queue.push(Service::Lastfm, item(ts));
        }
        assert_eq!(queue.lastfm.len(), QUEUE_LIMIT);
        assert_eq!(queue.lastfm[0].timestamp, 5);
        assert!(queue.listenbrainz.is_empty());
    }

    #[test]
    fn blank_names_are_dropped_and_others_trimmed() {
        let mut track = item(1);
        track.artist = "  Artist ".into();
        assert_eq!(track.clone().cleaned().unwrap().artist, "Artist");
        track.title = "   ".into();
        assert!(track.cleaned().is_none());
    }
}
