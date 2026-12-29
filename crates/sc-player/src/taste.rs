use std::time::Duration;

use sc_api::Call;
use serde::de::IgnoredAny;
use serde_json::Value;
use tokio::sync::watch;

use crate::player::Player;
use crate::telemetry::is_retryable;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TasteKind {
    Like,
    Superlike,
    Dislike,
    FullPlay,
    Skip,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TasteNote {
    pub kind: TasteKind,
    pub urn: String,
    pub share: Option<f64>,
}

impl Player {
    pub fn send_taste(&self, call: Call) {
        let api = self.0.api.clone();
        let weak = self.downgrade();
        self.0.taste.send_modify(|count| *count += 1);
        self.0.runtime.spawn(async move {
            match api.call::<IgnoredAny>(call).await {
                Ok(_) => {
                    if let Some(player) = weak.upgrade() {
                        player.0.telemetry.on_online_success();
                    }
                }
                Err(error) => {
                    tracing::debug!("[Player] taste write failed: {error}");
                }
            }
            if let Some(player) = weak.upgrade() {
                player
                    .0
                    .taste
                    .send_modify(|count| *count = count.saturating_sub(1));
            }
        });
    }

    pub(crate) fn send_play_event(&self, body: Value) {
        let api = self.0.api.clone();
        let weak = self.downgrade();
        self.0.taste.send_modify(|count| *count += 1);
        self.0.runtime.spawn(async move {
            let result = api
                .call::<IgnoredAny>(Call::post("/events").json(&body))
                .await;
            if let Some(player) = weak.upgrade() {
                match result {
                    Ok(_) => player.0.telemetry.on_online_success(),
                    Err(error) => {
                        if is_retryable(&error) {
                            player.0.telemetry.enqueue_event(body);
                        } else {
                            tracing::debug!("[Player] play event dropped: {error}");
                        }
                    }
                }
                player
                    .0
                    .taste
                    .send_modify(|count| *count = count.saturating_sub(1));
            }
        });
    }

    pub fn note_taste(&self, note: TasteNote) {
        let track = self.read(|state| {
            state
                .current
                .iter()
                .chain(state.queue.tracks.iter())
                .find(|t| t.urn == note.urn)
                .cloned()
        });
        self.note_track_taste(note, track.as_deref());
    }

    pub fn note_track_taste(&self, note: TasteNote, track: Option<&sc_model::Track>) {
        if let Some(track) = track.filter(|t| t.urn == note.urn) {
            std::sync::Arc::make_mut(&mut self.inputs().profile).record(&note, track);
        }
        let _ = self.0.notes.send(note);
    }

    pub fn taste_notes(&self) -> tokio::sync::broadcast::Receiver<TasteNote> {
        self.0.notes.subscribe()
    }

    pub async fn taste_landed(&self) {
        wait_taste(self.0.taste.subscribe(), self.0.timing.taste_wait).await;
    }
}

pub(crate) async fn wait_taste(mut writes: watch::Receiver<usize>, wait: Duration) {
    let landed = writes.wait_for(|count| *count == 0);
    let _ = tokio::time::timeout(wait, landed).await;
}
