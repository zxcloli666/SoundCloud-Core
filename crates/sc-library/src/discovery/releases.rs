use std::collections::HashSet;

use chrono::DateTime;
use sc_api::{ApiError, Call};
use sc_model::{Sharing, Track};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::discovery::tracks_of;
use crate::fetch::Page;
use crate::library::{Library, lock, now_ms};
use crate::pages::PageData;

pub const RELEASES_EVENT: &str = "library.releases";
pub(crate) const DOC_NAME: &str = "releases_seen";
pub(crate) const DOC_VERSION: u32 = 1;
pub(crate) const KEEP: usize = 300;
const RELEASE_DAYS: u64 = 14;
const DAY_MS: u64 = 86_400_000;
const NAMES_SHOWN: usize = 3;
const PAGE_SIZE: usize = 50;
const HEARD: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Release {
    pub track: Track,
    pub at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct Announcement {
    pub count: usize,
    pub artists: Vec<String>,
    pub more: bool,
    pub urns: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", default)]
pub(crate) struct Seen {
    pub owner: Option<String>,
    pub urns: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Uploads {
    collection: Vec<Track>,
    has_more: bool,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "snake_case")]
struct Heard {
    collection: Vec<HeardEntry>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "snake_case")]
struct HeardEntry {
    #[serde(alias = "trackUrn")]
    track_urn: Option<String>,
}

impl Library {
    pub(super) async fn releases_page(&self) -> Result<Page, ApiError> {
        let releases = self.fetch_releases(now_ms()).await?;
        let call = Call::get("/history")
            .query("limit", HEARD)
            .query("offset", 0);
        let heard = match self.0.api.call::<Heard>(call).await {
            Ok(heard) => heard
                .collection
                .into_iter()
                .filter_map(|entry| entry.track_urn)
                .collect(),
            Err(error) => {
                tracing::debug!("[Library] heard tracks failed: {error}");
                Vec::new()
            }
        };
        let tracks = releases.into_iter().map(|release| release.track).collect();
        Ok(Page::of(
            tracks_of(tracks),
            None,
            Some(PageData::Releases { heard }),
        ))
    }

    async fn fetch_releases(&self, now: u64) -> Result<Vec<Release>, ApiError> {
        let first = self.followed_uploads(0).await?;
        let mut tracks = first.collection;
        let past = tracks
            .last()
            .is_none_or(|last| uploaded_at(last) < now.saturating_sub(RELEASE_DAYS * DAY_MS));
        if first.has_more && !past {
            tracks.extend(self.followed_uploads(1).await?.collection);
        }
        let releases = tracks
            .into_iter()
            .filter(|track| !self.hides(track))
            .map(|track| Release {
                at: uploaded_at(&track),
                track,
            })
            .collect();
        Ok(recent_originals(releases, now))
    }

    async fn followed_uploads(&self, page: usize) -> Result<Uploads, ApiError> {
        let call = Call::get("/me/followings/tracks")
            .query("limit", PAGE_SIZE)
            .query("page", page);
        self.0.api.call(call).await
    }

    pub(crate) fn release_watch_changed(&self) {
        let premium = self.0.auth.session().premium;
        let notify = self
            .0
            .settings
            .read(|settings| settings.release_notifications);
        let active = premium && notify && self.me().is_some();
        let mut watch = lock(&self.0.release_watch);
        match (active, watch.is_some()) {
            (true, false) => *watch = Some(self.watch_releases()),
            (false, true) => {
                if let Some(task) = watch.take() {
                    task.abort();
                }
                self.0.releases_seen.set(Seen::default());
                self.clear_pending_release_toast();
            }
            (false, false) => {
                self.clear_pending_release_toast();
            }
            (true, true) => {}
        }
    }

    fn watch_releases(&self) -> tokio::task::AbortHandle {
        let weak = self.weak();
        let timing = self.0.timing.clone();
        let task = self.0.runtime.spawn(async move {
            tokio::time::sleep(timing.release_first).await;
            loop {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                Library(inner).check_releases().await;
                tokio::time::sleep(timing.release_every).await;
            }
        });
        task.abort_handle()
    }

    async fn check_releases(&self) {
        let Some(owner) = self.me() else {
            return;
        };
        let releases = match self.fetch_releases(now_ms()).await {
            Ok(releases) => releases,
            Err(error) => {
                tracing::debug!("[Library] release check failed: {error}");
                return;
            }
        };
        let urns: Vec<String> = releases
            .iter()
            .map(|release| release.track.urn.clone())
            .collect();
        let seen = self.0.releases_seen.get();
        if seen.owner.as_deref() != Some(owner.as_str()) {
            let mut urns = urns;
            urns.truncate(KEEP);
            self.0.releases_seen.set(Seen {
                owner: Some(owner),
                urns,
            });
            return;
        }
        let known: HashSet<String> = seen.urns.iter().cloned().collect();
        let fresh = unseen(&releases, &known);
        if fresh.is_empty() {
            return;
        }
        self.0.releases_seen.update(|seen| {
            let mut all = urns.clone();
            all.append(&mut seen.urns);
            let mut kept = HashSet::new();
            all.retain(|urn| kept.insert(urn.clone()));
            all.truncate(KEEP);
            seen.urns = all;
        });
        let summary = announcement(&fresh);
        self.notify_releases(&summary);
        self.0.releases.emit(&summary);
    }
}

pub(crate) fn recent_originals(releases: Vec<Release>, now: u64) -> Vec<Release> {
    let from = now.saturating_sub(RELEASE_DAYS * DAY_MS);
    let mut urns = HashSet::new();
    let mut kept: Vec<Release> = releases
        .into_iter()
        .filter(|release| release.track.sharing != Some(Sharing::Private))
        .filter(|release| release.at >= from && release.at <= now + DAY_MS)
        .filter(|release| urns.insert(release.track.urn.clone()))
        .collect();
    kept.sort_by_key(|release| std::cmp::Reverse(release.at));
    kept
}

pub(crate) fn unseen(releases: &[Release], seen: &HashSet<String>) -> Vec<Release> {
    releases
        .iter()
        .filter(|release| !seen.contains(&release.track.urn))
        .cloned()
        .collect()
}

pub(crate) fn announcement(fresh: &[Release]) -> Announcement {
    let mut names: Vec<String> = Vec::new();
    for release in fresh {
        let name = &release.track.user.username;
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    let more = names.len() > NAMES_SHOWN;
    names.truncate(NAMES_SHOWN);
    Announcement {
        count: fresh.len(),
        artists: names,
        more,
        urns: fresh
            .iter()
            .map(|release| release.track.urn.clone())
            .collect(),
    }
}

fn uploaded_at(track: &Track) -> u64 {
    let text = track
        .created_at
        .as_deref()
        .filter(|text| !text.is_empty())
        .or(track.release_date.as_deref())
        .unwrap_or_default();
    date_ms(text).unwrap_or_default()
}

fn date_ms(text: &str) -> Option<u64> {
    let at = DateTime::parse_from_rfc3339(text)
        .or_else(|_| DateTime::parse_from_str(text, "%Y/%m/%d %H:%M:%S %z"))
        .ok()?;
    u64::try_from(at.timestamp_millis()).ok()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const NOW: u64 = 1_793_707_200_000;

    fn release(id: i64, artist: &str, age_days: f64, private: bool) -> Release {
        let at = (NOW as f64 - age_days * DAY_MS as f64) as u64;
        let track = json!({
            "id": id,
            "urn": format!("soundcloud:tracks:{id}"),
            "title": format!("Track {id}"),
            "duration": 1000,
            "sharing": if private { "private" } else { "public" },
            "user": { "id": 1, "urn": format!("soundcloud:users:{artist}"), "username": artist },
        });
        Release {
            track: serde_json::from_value(track).unwrap(),
            at,
        }
    }

    fn ids(releases: &[Release]) -> Vec<i64> {
        releases.iter().map(|release| release.track.id).collect()
    }

    #[test]
    fn keeps_14_days_newest_first_drops_duplicates_and_private_tracks() {
        let picked = recent_originals(
            vec![
                release(1, "A", 3.0, false),
                release(2, "B", 0.2, false),
                release(3, "A", 15.0, false),
                release(1, "A", 3.0, false),
                release(4, "C", 1.0, true),
                release(5, "C", -3.0, false),
                release(6, "B", 13.9, false),
            ],
            NOW,
        );
        assert_eq!(ids(&picked), vec![2, 1, 6]);
    }

    #[test]
    fn since_last_check_only_urns_not_seen_before() {
        let all = recent_originals(
            vec![
                release(1, "A", 3.0, false),
                release(2, "B", 1.0, false),
                release(7, "C", 0.1, false),
            ],
            NOW,
        );
        let seen: HashSet<String> = ["soundcloud:tracks:1", "soundcloud:tracks:2"]
            .map(String::from)
            .into();
        assert_eq!(ids(&unseen(&all, &seen)), vec![7]);
        let everything = all
            .iter()
            .map(|release| release.track.urn.clone())
            .collect();
        assert!(unseen(&all, &everything).is_empty());
    }

    #[test]
    fn announcement_groups_artists_and_caps_names() {
        let fresh = vec![
            release(1, "A", 0.1, false),
            release(2, "A", 0.2, false),
            release(3, "B", 0.3, false),
            release(4, "C", 0.4, false),
            release(5, "D", 0.5, false),
        ];
        let all = announcement(&fresh);
        assert_eq!(
            (all.count, all.artists.clone(), all.more),
            (5, vec!["A".into(), "B".into(), "C".into()], true)
        );
        let two = announcement(&fresh[..2]);
        assert_eq!(
            (two.count, two.artists, two.more),
            (2, vec!["A".to_string()], false)
        );
    }

    #[test]
    fn upload_dates_read_iso_and_soundcloud_forms() {
        assert_eq!(date_ms("2026-11-03T12:00:00Z"), Some(NOW));
        assert_eq!(date_ms("2026/11/03 12:00:00 +0000"), Some(NOW));
        assert_eq!(date_ms("yesterday"), None);
    }
}
