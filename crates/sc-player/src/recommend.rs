use std::sync::Arc;
use std::time::Duration;

use sc_api::ApiError;
use sc_model::Track;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use ts_rs::TS;

use crate::autopilot::fetch;
use crate::player::{Player, PlayerWeak};
use crate::prefs::prefs;
use crate::taste::wait_taste;
use crate::types::Action;
use crate::view::{PlayerNow, PlayerQueue};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WaveSeed {
    User,
    Track(String),
    Artist(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaveAsk {
    pub seed: WaveSeed,
    pub cursor: Option<String>,
    pub limit: usize,
    pub moments: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, TS)]
#[serde(rename_all = "snake_case", default)]
pub struct WavePreviewAsk {
    #[ts(optional)]
    pub discovery: Option<f32>,
    #[ts(optional)]
    pub popularity: Option<f32>,
    #[ts(optional)]
    pub versions: Option<String>,
    #[ts(optional)]
    pub anchor: Option<String>,
    #[serde(deserialize_with = "de_opt_seed_ids")]
    #[ts(optional)]
    pub seed_tracks: Option<Vec<String>>,
    #[serde(deserialize_with = "de_opt_seed_ids")]
    #[ts(optional)]
    pub seed_artists: Option<Vec<String>>,
    #[ts(optional)]
    pub languages: Option<Vec<String>>,
    #[ts(optional)]
    pub genres: Option<Vec<String>>,
    #[ts(optional)]
    pub hide_listened: Option<bool>,
    #[ts(optional)]
    pub hide_liked: Option<bool>,
    #[ts(optional)]
    pub no_remixes: Option<bool>,
    #[ts(optional)]
    pub vibe: Option<String>,
    #[ts(optional)]
    pub energy: Option<f32>,
    #[ts(optional)]
    pub mood: Option<f32>,
    #[ts(optional)]
    pub focus: Option<f32>,
    #[ts(optional)]
    pub source_balance: Option<f32>,
    #[ts(optional)]
    pub era: Option<String>,
    #[ts(optional)]
    pub duration: Option<String>,
    #[ts(optional)]
    pub vocals: Option<String>,
    #[ts(optional)]
    pub exclude_genres: Option<Vec<String>>,
    #[ts(optional)]
    pub exclude_languages: Option<Vec<String>>,
    #[serde(deserialize_with = "de_opt_seed_ids")]
    #[ts(optional)]
    pub avoid_tracks: Option<Vec<String>>,
    #[serde(deserialize_with = "de_opt_seed_ids")]
    #[ts(optional)]
    pub avoid_artists: Option<Vec<String>>,
    #[ts(optional)]
    pub cluster: Option<u8>,
    #[ts(optional)]
    pub clear_cluster: Option<bool>,
    #[ts(optional)]
    pub limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SeedRef {
    Id(String),
    Item { id: String },
}

fn de_opt_seed_ids<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<String>>, D::Error> {
    let items = Option::<Vec<SeedRef>>::deserialize(deserializer)?;
    Ok(items.map(|list| {
        list.into_iter()
            .map(|entry| match entry {
                SeedRef::Id(id) | SeedRef::Item { id } => id,
            })
            .collect()
    }))
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WaveBatch {
    pub tracks: Vec<Track>,
    pub cursor: String,
}

pub struct WaveSnapshot {
    pub revision: u64,
    pub queue: PlayerQueue,
    pub now: PlayerNow,
    pub playable: bool,
    pub advancing: bool,
}

impl Player {
    pub async fn wave(&self, ask: WaveAsk) -> WaveBatch {
        wave_weak(&self.downgrade(), ask).await
    }

    pub async fn try_wave(&self, ask: WaveAsk) -> Result<WaveBatch, ApiError> {
        request(&self.downgrade(), ask).await
    }

    pub async fn wave_preview(&self, ask: WavePreviewAsk) -> Result<Value, ApiError> {
        let pref_snapshot = prefs(&self.0.app_store);
        fetch::wave_preview(&self.0.api, &ask, &pref_snapshot).await
    }

    pub async fn related(&self, urn: &str, limit: usize) -> Result<Vec<Track>, ApiError> {
        fetch::related(&self.0.api, urn, limit).await
    }

    pub async fn tracks_by_urns(&self, urns: Vec<String>) -> Vec<Track> {
        fetch::by_urns(&self.0.api, urns).await
    }

    pub fn wave_snapshot(&self) -> WaveSnapshot {
        self.read(|s| WaveSnapshot {
            revision: s.queue.rev,
            queue: PlayerQueue::of(s),
            now: PlayerNow::of(s),
            playable: self.has_next(s),
            advancing: self.advancing(),
        })
    }

    pub fn begin_wave_refill(&self, revision: u64) {
        self.read(|s| {
            if s.queue.rev == revision {
                self.0.queue_changed.send_replace(None);
            }
        });
    }

    pub fn queue_revision(&self) -> u64 {
        self.read(|state| state.queue.rev)
    }

    pub fn append_wave_if_current(&self, revision: u64, tracks: Vec<Track>) -> bool {
        if !self.allowed(Action::Control) {
            return false;
        }
        self.change(|state| {
            if state.queue.rev != revision {
                return false;
            }
            if tracks.is_empty() {
                self.0.queue_changed.send_replace(Some(revision));
            }
            state
                .queue
                .add(tracks.into_iter().map(Arc::new).collect(), None);
            true
        })
    }
}

pub(crate) async fn wave_weak(weak: &PlayerWeak, ask: WaveAsk) -> WaveBatch {
    request(weak, ask).await.unwrap_or_default()
}

async fn request(weak: &PlayerWeak, ask: WaveAsk) -> Result<WaveBatch, ApiError> {
    let Some((writes, wait)) = weak
        .upgrade()
        .map(|player| (player.0.taste.subscribe(), player.0.timing.taste_wait))
    else {
        return Err(ApiError::Decode("wave cancelled".into()));
    };
    wait_taste(writes, wait).await;
    let Some((api, pref_snapshot)) = weak
        .upgrade()
        .map(|player| (player.0.api.clone(), prefs(&player.0.app_store)))
    else {
        return Err(ApiError::Decode("wave cancelled".into()));
    };
    let Ok(batch) = tokio::time::timeout(
        Duration::from_secs(14),
        fetch::wave(&api, &ask, &pref_snapshot),
    )
    .await
    else {
        tracing::debug!("[Player] wave deadline exceeded");
        return Err(ApiError::Decode("wave cancelled".into()));
    };
    let Some(player) = weak.upgrade() else {
        return Err(ApiError::Decode("wave cancelled".into()));
    };
    let batch = batch?;
    Ok(WaveBatch {
        tracks: player.shown_wave(batch.tracks, pref_snapshot.soundwave_hide_liked),
        cursor: batch.cursor,
    })
}
