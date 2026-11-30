pub(crate) mod comments;
mod dislikes;
mod follows;
pub(crate) mod likes;
pub(crate) mod moments;
pub(crate) mod order;
mod seed;
mod superlikes;
pub(crate) mod talk;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use sc_api::Call;
use sc_model::Track;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use tokio::time::Instant;
use ts_rs::TS;

use crate::library::Library;
use crate::reactions::order::OrderTarget;

pub use dislikes::DislikeUndo;
pub use likes::LikedTracks;

pub const REACTION_FAMILY: &str = "reaction:";
pub const COUNTS_KEY: &str = "library.counts";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Reaction {
    pub liked: bool,
    pub superliked: bool,
    pub disliked: bool,
    pub followed: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct ReactionCounts {
    pub disliked: u32,
    pub superlikes: Option<SuperlikeQuota>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LikedChange {
    Seen(Arc<Vec<Track>>),
    Snapshot {
        tracks: Arc<Vec<Track>>,
        complete: bool,
        confirmed_empty: bool,
    },
    Liked {
        urn: String,
        track: Option<Arc<Track>>,
    },
    Unliked {
        urn: String,
    },
    Placed {
        urn: String,
        target: OrderTarget,
    },
}

#[derive(Default)]
pub(crate) struct Marks {
    pub flags: HashMap<String, Reaction>,
    pub touched: HashSet<String>,
    pub dislikes_loaded: bool,
    pub checked: HashMap<String, Instant>,
    pub writing: HashSet<String>,
    pub dropped: HashSet<String>,
    pub quota: Option<SuperlikeQuota>,
    pub quota_at: Option<(Instant, bool)>,
}

impl Library {
    pub fn reaction(&self, urn: &str) -> Reaction {
        self.marks().flags.get(urn).copied().unwrap_or_default()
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
        marks.touched.insert(urn.to_string());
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
    }

    pub(crate) async fn write(&self, call: Call) -> Result<(), sc_api::ApiError> {
        let path = call.path.clone();
        self.0.api.call::<IgnoredAny>(call).await?;
        self.note_write(&path);
        Ok(())
    }

    pub(crate) fn taste(&self, urn: &str, event: &str) {
        if urn.starts_with("local:") {
            return;
        }
        let Some(me) = self.me() else {
            return;
        };
        let body = serde_json::json!({ "scUserId": me, "scTrackId": urn, "eventType": event });
        let api = self.0.api.clone();
        self.0.runtime.spawn(async move {
            if let Err(error) = api
                .call::<IgnoredAny>(Call::post("/events").json(&body))
                .await
            {
                tracing::debug!("[Library] taste event failed: {error}");
            }
        });
    }
}
