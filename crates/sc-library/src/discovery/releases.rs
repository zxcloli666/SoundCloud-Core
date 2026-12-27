use std::collections::HashSet;

use chrono::{DateTime, NaiveDate};
use sc_api::{ApiError, Call};
use sc_model::{Sharing, Track};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::collection::CollectionSync;
use crate::discovery::releases_model::{ReleaseAlbum, ReleaseEntry, is_unreleased_snippet_title};
use crate::discovery::tracks_of;
use crate::fetch::{Next, Page};
use crate::library::{Library, lock, now_ms};
use crate::pages::PageData;

pub const RELEASES_EVENT: &str = "library.releases";
pub(crate) const DOC_NAME: &str = "releases_seen";
pub(crate) const DOC_VERSION: u32 = 1;
pub(crate) const KEEP: usize = 300;
const RELEASE_DAYS: u64 = 14;
const DAY_MS: u64 = 86_400_000;
const NAMES_SHOWN: usize = 3;
const RELEASES_PAGE_SIZE: usize = 20;
const LEGACY_PAGE_SIZE: usize = 50;
const HEARD: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Release {
    pub key: String,
    pub artist: String,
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

#[derive(Deserialize)]
struct ReleasesResponse {
    collection: Vec<RawReleaseItem>,
    #[serde(default)]
    has_more: bool,
    #[serde(default, alias = "followingsSync")]
    followings_sync: Option<CollectionSync>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum RawReleaseItem {
    Album {
        #[serde(default)]
        album_id: Option<String>,
        #[serde(default)]
        sc_playlist_urn: Option<String>,
        title: String,
        #[serde(default)]
        artist_name: String,
        #[serde(default)]
        artist_id: Option<String>,
        #[serde(default)]
        cover_url: Option<String>,
        #[serde(default)]
        release_type: String,
        #[serde(default)]
        track_count: u32,
        #[serde(default)]
        available_track_count: u32,
        #[serde(default)]
        released_at: Option<String>,
        #[serde(default)]
        track_urns: Vec<String>,
    },
    Track {
        #[serde(default)]
        released_at: Option<String>,
        track: Box<Track>,
    },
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
    pub(super) async fn releases_page(&self, at: Option<&Next>) -> Result<Page, ApiError> {
        let page_num = match at {
            Some(Next::Page(number)) => *number,
            _ => 0,
        };
        let (entries, tracks, has_more, sync) = match self.followed_releases(page_num).await {
            Ok(response) => self.parse_releases_response(response),
            Err(error) if is_legacy_fallback(&error) => {
                self.legacy_releases_page(page_num).await?
            }
            Err(error) => return Err(error),
        };
        let heard = if page_num == 0 {
            self.fetch_heard().await
        } else {
            Vec::new()
        };
        Ok(Page {
            items: tracks_of(tracks),
            next: has_more.then_some(Next::Page(page_num + 1)),
            sync,
            total: None,
            doc: Some(PageData::Releases { heard, entries }),
            capped: false,
        })
    }

    async fn fetch_heard(&self) -> Vec<String> {
        let call = Call::get("/history")
            .query("limit", HEARD)
            .query("offset", 0);
        match self.0.api.call::<Heard>(call).await {
            Ok(heard) => heard
                .collection
                .into_iter()
                .filter_map(|entry| entry.track_urn)
                .collect(),
            Err(error) => {
                tracing::debug!("[Library] heard tracks failed: {error}");
                Vec::new()
            }
        }
    }

    async fn followed_releases(&self, page: usize) -> Result<ReleasesResponse, ApiError> {
        let call = Call::get("/me/followings/releases")
            .query("limit", RELEASES_PAGE_SIZE)
            .query("page", page);
        self.0.api.call(call).await
    }

    async fn followed_uploads(&self, page: usize) -> Result<Uploads, ApiError> {
        let call = Call::get("/me/followings/tracks")
            .query("limit", LEGACY_PAGE_SIZE)
            .query("page", page);
        self.0.api.call(call).await
    }

    fn parse_releases_response(
        &self,
        response: ReleasesResponse,
    ) -> (
        Vec<ReleaseEntry>,
        Vec<Track>,
        bool,
        Option<CollectionSync>,
    ) {
        let mut entries = Vec::with_capacity(response.collection.len());
        let mut tracks = Vec::new();
        let mut seen = HashSet::new();
        for item in response.collection {
            match item {
                RawReleaseItem::Album {
                    album_id,
                    sc_playlist_urn,
                    title,
                    artist_name,
                    artist_id,
                    cover_url,
                    release_type,
                    track_count,
                    available_track_count,
                    released_at,
                    track_urns,
                } => {
                    if title.trim().is_empty() || is_unreleased_snippet_title(&title) {
                        continue;
                    }
                    let key = album_release_key(
                        album_id.as_deref(),
                        sc_playlist_urn.as_deref(),
                        &artist_name,
                        &title,
                    );
                    if !seen.insert(key.clone()) {
                        continue;
                    }
                    entries.push(ReleaseEntry::Album {
                        album: ReleaseAlbum {
                            key,
                            album_id,
                            sc_playlist_urn,
                            title,
                            artist_name,
                            artist_id,
                            cover_url,
                            release_type,
                            track_count,
                            available_track_count,
                            released_at,
                            track_urns,
                        },
                    });
                }
                RawReleaseItem::Track { released_at, track } => {
                    if track.sharing == Some(Sharing::Private)
                        || self.hides(&track)
                        || is_unreleased_snippet_title(&track.title)
                    {
                        continue;
                    }
                    if !seen.insert(track.urn.clone()) {
                        continue;
                    }
                    let urn = track.urn.clone();
                    let date = released_at
                        .or_else(|| track.created_at.clone())
                        .or_else(|| track.release_date.clone());
                    tracks.push(*track);
                    entries.push(ReleaseEntry::Track {
                        urn,
                        released_at: date,
                    });
                }
            }
        }
        (entries, tracks, response.has_more, response.followings_sync)
    }

    async fn legacy_releases_page(
        &self,
        page: usize,
    ) -> Result<(Vec<ReleaseEntry>, Vec<Track>, bool, Option<CollectionSync>), ApiError> {
        let now = now_ms();
        let uploads = self.followed_uploads(page).await?;
        let from = now.saturating_sub(RELEASE_DAYS * DAY_MS);
        let mut entries = Vec::new();
        let mut tracks = Vec::new();
        let mut seen = HashSet::new();
        for track in uploads.collection {
            let at = uploaded_at(&track);
            if track.sharing == Some(Sharing::Private)
                || self.hides(&track)
                || is_unreleased_snippet_title(&track.title)
                || at < from
                || at > now + DAY_MS
                || !seen.insert(track.urn.clone())
            {
                continue;
            }
            let urn = track.urn.clone();
            let date = track
                .created_at
                .clone()
                .filter(|text| !text.is_empty())
                .or_else(|| track.release_date.clone());
            tracks.push(track);
            entries.push(ReleaseEntry::Track {
                urn,
                released_at: date,
            });
        }
        let has_more = uploads.has_more && !tracks.is_empty();
        Ok((entries, tracks, has_more, None))
    }

    async fn fetch_recent_releases(&self, now: u64) -> Result<Vec<Release>, ApiError> {
        match self.followed_releases(0).await {
            Ok(response) => {
                let (entries, tracks, _, _) = self.parse_releases_response(response);
                let by_urn: std::collections::HashMap<&str, &Track> = tracks
                    .iter()
                    .map(|track| (track.urn.as_str(), track))
                    .collect();
                let list = entries
                    .into_iter()
                    .filter_map(|entry| match entry {
                        ReleaseEntry::Album { album } => {
                            let at = album
                                .released_at
                                .as_deref()
                                .and_then(date_ms)
                                .unwrap_or(now);
                            Some(Release {
                                key: album.key,
                                artist: album.artist_name,
                                at,
                            })
                        }
                        ReleaseEntry::Track { urn, released_at } => {
                            let track = by_urn.get(urn.as_str())?;
                            let at = released_at
                                .as_deref()
                                .and_then(date_ms)
                                .unwrap_or_else(|| uploaded_at(track));
                            Some(Release {
                                key: urn,
                                artist: track.user.username.clone(),
                                at,
                            })
                        }
                    })
                    .collect();
                Ok(recent_originals(list, now))
            }
            Err(error) if is_legacy_fallback(&error) => {
                let first = self.followed_uploads(0).await?;
                let list = first
                    .collection
                    .into_iter()
                    .filter(|track| track.sharing != Some(Sharing::Private) && !self.hides(track))
                    .map(|track| Release {
                        at: uploaded_at(&track),
                        key: track.urn,
                        artist: track.user.username,
                    })
                    .collect();
                Ok(recent_originals(list, now))
            }
            Err(error) => Err(error),
        }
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
        let releases = match self.fetch_recent_releases(now_ms()).await {
            Ok(releases) => releases,
            Err(error) => {
                tracing::debug!("[Library] release check failed: {error}");
                return;
            }
        };
        let urns: Vec<String> = releases.iter().map(|release| release.key.clone()).collect();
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

fn is_legacy_fallback(error: &ApiError) -> bool {
    error.status() == Some(404) || matches!(error, ApiError::Decode(_))
}

fn album_release_key(
    album_id: Option<&str>,
    sc_playlist_urn: Option<&str>,
    artist_name: &str,
    title: &str,
) -> String {
    if let Some(id) = album_id.map(str::trim).filter(|s| !s.is_empty()) {
        return format!("album:{id}");
    }
    if let Some(urn) = sc_playlist_urn.map(str::trim).filter(|s| !s.is_empty()) {
        return format!("playlist:{urn}");
    }
    format!("album:{artist_name}:{title}")
}

pub(crate) fn recent_originals(releases: Vec<Release>, now: u64) -> Vec<Release> {
    let from = now.saturating_sub(RELEASE_DAYS * DAY_MS);
    let mut keys = HashSet::new();
    let mut kept: Vec<Release> = releases
        .into_iter()
        .filter(|release| release.at >= from && release.at <= now + DAY_MS)
        .filter(|release| keys.insert(release.key.clone()))
        .collect();
    kept.sort_by_key(|release| std::cmp::Reverse(release.at));
    kept
}

pub(crate) fn unseen(releases: &[Release], seen: &HashSet<String>) -> Vec<Release> {
    releases
        .iter()
        .filter(|release| !seen.contains(&release.key))
        .cloned()
        .collect()
}

pub(crate) fn announcement(fresh: &[Release]) -> Announcement {
    let mut names: Vec<String> = Vec::new();
    for release in fresh {
        if !release.artist.is_empty() && !names.contains(&release.artist) {
            names.push(release.artist.clone());
        }
    }
    let more = names.len() > NAMES_SHOWN;
    names.truncate(NAMES_SHOWN);
    Announcement {
        count: fresh.len(),
        artists: names,
        more,
        urns: fresh.iter().map(|release| release.key.clone()).collect(),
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

pub(crate) fn date_ms(text: &str) -> Option<u64> {
    let trimmed = text.trim();
    if let Ok(at) = DateTime::parse_from_rfc3339(trimmed)
        .or_else(|_| DateTime::parse_from_str(trimmed, "%Y/%m/%d %H:%M:%S %z"))
    {
        return u64::try_from(at.timestamp_millis()).ok();
    }
    let date = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").ok()?;
    let at = date.and_hms_opt(0, 0, 0)?.and_utc();
    u64::try_from(at.timestamp_millis()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_793_707_200_000;

    fn release(id: i64, artist: &str, age_days: f64) -> Release {
        let at = (NOW as f64 - age_days * DAY_MS as f64) as u64;
        Release {
            key: format!("soundcloud:tracks:{id}"),
            artist: artist.into(),
            at,
        }
    }

    fn keys(releases: &[Release]) -> Vec<String> {
        releases.iter().map(|release| release.key.clone()).collect()
    }

    #[test]
    fn keeps_14_days_newest_first_and_drops_duplicates() {
        let picked = recent_originals(
            vec![
                release(1, "A", 3.0),
                release(2, "B", 0.2),
                release(3, "A", 15.0),
                release(1, "A", 3.0),
                release(5, "C", -3.0),
                release(6, "B", 13.9),
            ],
            NOW,
        );
        assert_eq!(
            keys(&picked),
            vec![
                "soundcloud:tracks:2",
                "soundcloud:tracks:1",
                "soundcloud:tracks:6"
            ]
        );
    }

    #[test]
    fn since_last_check_only_keys_not_seen_before() {
        let all = recent_originals(
            vec![
                release(1, "A", 3.0),
                release(2, "B", 1.0),
                release(7, "C", 0.1),
            ],
            NOW,
        );
        let seen: HashSet<String> = ["soundcloud:tracks:1", "soundcloud:tracks:2"]
            .map(String::from)
            .into();
        assert_eq!(keys(&unseen(&all, &seen)), vec!["soundcloud:tracks:7"]);
        let everything = all.iter().map(|release| release.key.clone()).collect();
        assert!(unseen(&all, &everything).is_empty());
    }

    #[test]
    fn announcement_groups_artists_and_caps_names() {
        let fresh = vec![
            release(1, "A", 0.1),
            release(2, "A", 0.2),
            release(3, "B", 0.3),
            release(4, "C", 0.4),
            release(5, "D", 0.5),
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
    fn upload_dates_read_iso_soundcloud_and_naive_date_forms() {
        assert_eq!(date_ms("2026-11-03T12:00:00Z"), Some(NOW));
        assert_eq!(date_ms("2026/11/03 12:00:00 +0000"), Some(NOW));
        assert_eq!(date_ms("2026-11-03"), Some(NOW - 12 * 3_600_000));
        assert_eq!(date_ms("yesterday"), None);
    }
}
