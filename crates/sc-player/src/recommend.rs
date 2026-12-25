use sc_api::ApiError;
use sc_model::Track;

use crate::autopilot::fetch;
use crate::player::{Player, PlayerWeak};
use crate::prefs::prefs;
use crate::taste::wait_taste;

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

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WaveBatch {
    pub tracks: Vec<Track>,
    pub cursor: String,
}

impl Player {
    pub async fn wave(&self, ask: WaveAsk) -> WaveBatch {
        wave_weak(&self.downgrade(), ask).await
    }

    pub async fn related(&self, urn: &str, limit: usize) -> Result<Vec<Track>, ApiError> {
        fetch::related(&self.0.api, urn, limit).await
    }

    pub async fn tracks_by_urns(&self, urns: Vec<String>) -> Vec<Track> {
        fetch::by_urns(&self.0.api, urns).await
    }
}

pub(crate) async fn wave_weak(weak: &PlayerWeak, ask: WaveAsk) -> WaveBatch {
    let Some((writes, wait)) = weak
        .upgrade()
        .map(|player| (player.0.taste.subscribe(), player.0.timing.taste_wait))
    else {
        return WaveBatch::default();
    };
    wait_taste(writes, wait).await;
    let Some((api, pref_snapshot)) = weak
        .upgrade()
        .map(|player| (player.0.api.clone(), prefs(&player.0.app_store)))
    else {
        return WaveBatch::default();
    };
    let batch = fetch::wave(&api, &ask, &pref_snapshot).await;
    let Some(player) = weak.upgrade() else {
        return WaveBatch::default();
    };
    WaveBatch {
        tracks: player.shown_wave(batch.tracks, pref_snapshot.soundwave_hide_liked),
        cursor: batch.cursor,
    }
}
