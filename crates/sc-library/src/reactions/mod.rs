pub(crate) mod comments;
mod dislikes;
mod follows;
pub(crate) mod likes;
pub(crate) mod moments;
pub(crate) mod order;
pub(crate) mod owned;
mod seed;
mod superlikes;
pub(crate) mod talk;

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use sc_api::Call;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use tokio::time::Instant;
use ts_rs::TS;

use sc_player::{TasteKind, TasteNote};

use crate::aged::AgedMap;
use crate::library::Library;

pub use dislikes::DislikeUndo;
pub use likes::LikedTracks;
pub use owned::{OWNED_KEY, Owned};

pub const REACTION_FAMILY: &str = "reaction:";
pub const COUNTS_KEY: &str = "library.counts";

pub(crate) const CHECK_FRESH: Duration = Duration::from_secs(5 * 60);
pub(crate) const TOUCHED_TTL: Duration = Duration::from_secs(10 * 60);
pub(crate) const MAX_MARKS_CHECKED_BYTES: usize = 256 * 1024;
pub(crate) const MAX_MARKS_TOUCHED_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct Reaction {
    pub liked: bool,
    pub superliked: bool,
    pub disliked: bool,
    pub followed: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct SuperlikeQuota {
    pub used: u32,
    pub limit: Option<u32>,
}

impl SuperlikeQuota {
    pub fn full(&self) -> bool {
        self.limit.is_some_and(|limit| self.used >= limit)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct ReactionCounts {
    pub disliked: u32,
    pub superlikes: Option<SuperlikeQuota>,
}

pub(crate) struct Marks {
    pub flags: HashMap<String, Reaction>,
    pub touched: AgedMap<()>,
    pub dislikes_loaded: bool,
    pub checked: AgedMap<()>,
    pub writing: HashSet<String>,
    pub dropped: HashSet<String>,
    pub quota: Option<SuperlikeQuota>,
    pub quota_at: Option<(Instant, bool)>,
}

impl Default for Marks {
    fn default() -> Self {
        Self {
            flags: HashMap::new(),
            touched: AgedMap::new(MAX_MARKS_TOUCHED_BYTES, Some(TOUCHED_TTL)),
            dislikes_loaded: false,
            checked: AgedMap::new(MAX_MARKS_CHECKED_BYTES, Some(CHECK_FRESH)),
            writing: HashSet::new(),
            dropped: HashSet::new(),
            quota: None,
            quota_at: None,
        }
    }
}

impl Marks {
    pub(crate) fn is_touched(&self, urn: &str) -> bool {
        self.touched.contains_key(urn)
    }

    pub(crate) fn mark_touched(&mut self, urn: String, now: Instant) {
        let writing = &self.writing;
        self.touched
            .insert_keeping(urn, (), now, |key, _| writing.contains(key));
    }

    pub(crate) fn record_check(&mut self, urn: String, now: Instant) {
        self.checked.insert(urn, (), now);
    }

    pub(crate) fn sweep(&mut self, now: Instant, live: &HashSet<String>) {
        self.checked.sweep(now);
        let writing = &self.writing;
        self.touched
            .sweep_keeping(now, |key, _| live.contains(key) || writing.contains(key));
    }
}

impl Library {
    pub fn reaction(&self, urn: &str) -> Reaction {
        self.marks().flags.get(urn).copied().unwrap_or_default()
    }

    pub fn like_catalog_album(&self, album_id: &str, on: bool) -> bool {
        let id = album_id.trim();
        if id.is_empty() {
            return false;
        }
        self.0
            .settings
            .update(|settings| {
                settings.liked_catalog_albums.retain(|item| item != id);
                if on {
                    settings.liked_catalog_albums.insert(0, id.to_owned());
                }
                Ok(())
            })
            .is_ok()
    }

    pub fn is_catalog_album_liked(&self, album_id: &str) -> bool {
        let id = album_id.trim();
        !id.is_empty()
            && self
                .0
                .settings
                .read(|settings| settings.liked_catalog_albums.iter().any(|item| item == id))
    }

    pub fn liked_catalog_albums(&self) -> Vec<String> {
        self.0
            .settings
            .read(|settings| settings.liked_catalog_albums.clone())
    }

    pub(crate) fn set_flags(
        &self,
        marks: &mut Marks,
        urn: &str,
        change: impl FnOnce(&mut Reaction),
    ) -> Reaction {
        let before = marks.flags.get(urn).copied().unwrap_or_default();
        let mut after = before;
        change(&mut after);
        if after != before {
            if after == Reaction::default() {
                marks.flags.remove(urn);
                self.0.reactions.remove(urn);
            } else {
                marks.flags.insert(urn.to_string(), after);
                self.0.reactions.set(urn, after);
            }
        }
        before
    }

    pub(crate) fn flag(&self, urn: &str, change: impl FnOnce(&mut Reaction)) -> Reaction {
        let mut marks = self.marks();
        marks.mark_touched(urn.to_string(), Instant::now());
        self.set_flags(&mut marks, urn, change)
    }

    pub(crate) fn publish_counts(&self) {
        let counts = {
            let marks = self.marks();
            ReactionCounts {
                disliked: marks.flags.values().filter(|flags| flags.disliked).count() as u32,
                superlikes: marks.quota,
            }
        };
        if self.0.counts.read(|known| *known != counts) {
            self.0.counts.set(counts);
        }
    }

    pub(crate) fn push_disliked(&self) {
        let disliked: HashSet<String> = self
            .marks()
            .flags
            .iter()
            .filter(|(_, flags)| flags.disliked)
            .map(|(urn, _)| urn.clone())
            .collect();
        self.0.player.set_disliked(disliked);
        self.publish_counts();
    }

    pub(crate) fn push_liked(&self) {
        let liked: HashSet<String> = self
            .marks()
            .flags
            .iter()
            .filter(|(_, flags)| flags.liked || flags.superliked)
            .map(|(urn, _)| urn.clone())
            .collect();
        self.0.player.set_liked(liked);
    }

    pub(crate) fn forget_reactions(&self) {
        let urns: Vec<String> = {
            let mut marks = self.marks();
            let urns = marks.flags.keys().cloned().collect();
            *marks = Marks::default();
            urns
        };
        for urn in urns {
            self.0.reactions.remove(&urn);
        }
        self.push_disliked();
        self.push_liked();
    }

    pub(crate) async fn write(&self, call: Call) -> Result<(), sc_api::ApiError> {
        let path = call.path.clone();
        self.0.api.call::<IgnoredAny>(call).await?;
        self.note_write(&path);
        Ok(())
    }

    pub(crate) fn taste(&self, urn: &str, kind: TasteKind) {
        if !remote(urn) {
            return;
        }
        self.0.player.note_taste(TasteNote {
            kind,
            urn: urn.to_string(),
            share: None,
        });
        let event = match kind {
            TasteKind::Like => "like",
            TasteKind::Dislike => "dislike",
            _ => return,
        };
        let Some(me) = self.me() else {
            return;
        };
        let body = serde_json::json!({ "scUserId": me, "scTrackId": urn, "eventType": event });
        self.0.player.send_taste(Call::post("/events").json(&body));
    }
}

pub(crate) fn remote(urn: &str) -> bool {
    !urn.starts_with("local:")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_checked_drops_expired_on_sweep() {
        let mut marks = Marks::default();
        let t0 = Instant::now();
        marks.record_check("soundcloud:users:old".into(), t0);
        marks.record_check(
            "soundcloud:users:fresh".into(),
            t0 + CHECK_FRESH - Duration::from_secs(5),
        );
        marks.sweep(t0 + CHECK_FRESH + Duration::from_secs(1), &HashSet::new());
        assert!(!marks.checked.contains_key("soundcloud:users:old"));
        assert!(marks.checked.contains_key("soundcloud:users:fresh"));
    }

    #[test]
    fn marks_touched_keeps_live_and_writing_across_sweep_and_trim() {
        let mut marks = Marks::default();
        let t0 = Instant::now();
        marks.writing.insert("soundcloud:tracks:writing".into());
        marks.mark_touched("soundcloud:tracks:writing".into(), t0);
        marks.mark_touched("soundcloud:tracks:live".into(), t0);
        marks.mark_touched("soundcloud:tracks:gone".into(), t0);
        for i in 0..5000u64 {
            marks.mark_touched(
                format!("soundcloud:tracks:pad:{i:06}"),
                t0 + Duration::from_millis(i + 1),
            );
        }
        assert!(marks.is_touched("soundcloud:tracks:writing"));
        assert!(!marks.is_touched("soundcloud:tracks:gone"));
        let live = HashSet::from(["soundcloud:tracks:live".to_string()]);
        marks.mark_touched("soundcloud:tracks:live".into(), t0);
        marks.sweep(t0 + TOUCHED_TTL + Duration::from_secs(10), &live);
        assert!(marks.is_touched("soundcloud:tracks:writing"));
        assert!(marks.is_touched("soundcloud:tracks:live"));
        assert!(!marks.is_touched("soundcloud:tracks:pad:004999"));
    }
}
