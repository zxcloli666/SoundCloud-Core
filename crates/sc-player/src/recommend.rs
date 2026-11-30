use sc_api::ApiError;
use sc_model::Track;

use crate::autopilot::fetch;
use crate::player::Player;
use crate::prefs::prefs;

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
        self.taste_landed().await;
        let prefs = prefs(&self.0.app_store);
        let batch = fetch::wave(&self.0.api, &ask, &prefs).await;
        WaveBatch {
            tracks: self.shown(batch.tracks),
            cursor: batch.cursor,
        }
    }

    pub async fn related(&self, urn: &str, limit: usize) -> Result<Vec<Track>, ApiError> {
        fetch::related(&self.0.api, urn, limit).await
    }

    pub async fn tracks_by_urns(&self, urns: Vec<String>) -> Vec<Track> {
        fetch::by_urns(&self.0.api, urns).await
    }
}
