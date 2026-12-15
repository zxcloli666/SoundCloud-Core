use sc_api::Call;
use sc_model::Track;
use sc_model::display::{artist_display, display_title};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::json;

use super::Deck;
use super::listened::{HistoryOutcome, Report};
use super::run::Msg;
use crate::autopilot::is_local;
use crate::clock::{now_ms, utc_rfc3339};
use crate::telemetry::is_retryable;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Row {
    id: Option<String>,
}

impl Deck {
    pub(crate) fn begin_history(&mut self, track: &Track) {
        if is_local(&track.urn) || track.title.is_empty() {
            return;
        }
        self.history_token += 1;
        let token = self.history_token;
        if let Some(report) = self.meter.begin(token) {
            self.send_listened(report);
        }
        let artist = artist_display(track).primary;
        let now = now_ms();
        let local_id = format!("local-{now}-{token}");
        let body = json!({
            "scTrackId": track.urn,
            "title": display_title(track),
            "artistName": if artist.is_empty() { track.user.username.clone() } else { artist },
            "artistUrn": track.user.urn,
            "artworkUrl": track.artwork_url,
            "duration": track.duration,
            "playedAt": utc_rfc3339(now),
        });
        let player = self.kit.player.clone();
        let api = player.0.api.clone();
        let tx = self.kit.tx.clone();
        tokio::spawn(async move {
            let outcome = match api
                .call::<Option<Row>>(Call::post("/history").json(&body))
                .await
            {
                Ok(row) => {
                    player.0.telemetry.on_online_success();
                    HistoryOutcome::Resolved(row.and_then(|row| row.id))
                }
                Err(error) if is_retryable(&error) => {
                    tracing::info!("[Deck] history queued offline: {error}");
                    player.0.telemetry.enqueue_history(local_id.clone(), body);
                    HistoryOutcome::Queued(local_id)
                }
                Err(error) => {
                    tracing::info!("[Deck] history row not written: {error}");
                    HistoryOutcome::Dropped
                }
            };
            let _ = tx.send(Msg::History { token, outcome });
        });
    }

    pub(crate) fn on_history(&mut self, token: u64, outcome: HistoryOutcome) {
        for report in self.meter.identify(token, outcome) {
            self.send_listened(report);
        }
    }

    pub(crate) fn flush_listened(&mut self) {
        if let Some(report) = self.meter.flush() {
            self.send_listened(report);
        }
    }

    pub(crate) fn send_listened(&self, report: Report) {
        match report {
            Report::Server(id, ms) => {
                let player = self.kit.player.clone();
                let api = player.0.api.clone();
                let call = Call::post(format!("/history/{id}/listened"))
                    .json(&json!({ "listenedMs": ms }));
                tokio::spawn(async move {
                    match api.call::<IgnoredAny>(call).await {
                        Ok(_) => player.0.telemetry.on_online_success(),
                        Err(error) if is_retryable(&error) => {
                            player.0.telemetry.enqueue_listened(id, ms);
                        }
                        Err(error) => tracing::debug!("[Deck] {error}"),
                    }
                });
            }
            Report::Queued(local_id, ms) => {
                self.kit.player.0.telemetry.attach_listened(&local_id, ms);
            }
        }
    }
}
