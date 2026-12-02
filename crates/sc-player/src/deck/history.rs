use sc_api::Call;
use sc_model::Track;
use sc_model::display::{artist_display, display_title};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::json;

use super::Deck;
use super::listened::Report;
use super::run::Msg;
use crate::autopilot::is_local;
use crate::types::RepeatMode;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Row {
    id: Option<String>,
}

impl Deck {
    pub(crate) fn begin_history(&mut self, track: &Track) {
        let looping = self
            .kit
            .player
            .read(|state| state.queue.repeat == RepeatMode::One);
        if is_local(&track.urn) || track.title.is_empty() || looping {
            return;
        }
        self.history_token += 1;
        let token = self.history_token;
        if let Some(report) = self.meter.begin(token) {
            self.send_listened(report);
        }
        let artist = artist_display(track).primary;
        let body = json!({
            "scTrackId": track.urn,
            "title": display_title(track),
            "artistName": if artist.is_empty() { track.user.username.clone() } else { artist },
            "artistUrn": track.user.urn,
            "artworkUrl": track.artwork_url,
            "duration": track.duration,
        });
        let api = self.kit.player.0.api.clone();
        let tx = self.kit.tx.clone();
        tokio::spawn(async move {
            let id = match api
                .call::<Option<Row>>(Call::post("/history").json(&body))
                .await
            {
                Ok(row) => row.and_then(|row| row.id),
                Err(error) => {
                    tracing::info!("[Deck] history row not written: {error}");
                    None
                }
            };
            let _ = tx.send(Msg::History { token, id });
        });
    }

    pub(crate) fn on_history(&mut self, token: u64, id: Option<String>) {
        for report in self.meter.identify(token, id) {
            self.send_listened(report);
        }
    }

    pub(crate) fn flush_listened(&mut self) {
        if let Some(report) = self.meter.flush() {
            self.send_listened(report);
        }
    }

    pub(crate) fn send_listened(&self, (id, ms): Report) {
        let call = Call::post(format!("/history/{id}/listened")).json(&json!({ "listenedMs": ms }));
        self.post(call);
    }

    pub(crate) fn post(&self, call: Call) {
        let api = self.kit.player.0.api.clone();
        tokio::spawn(async move {
            if let Err(error) = api.call::<IgnoredAny>(call).await {
                tracing::debug!("[Deck] {error}");
            }
        });
    }
}
