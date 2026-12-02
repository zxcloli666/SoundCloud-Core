use std::time::Duration;

use sc_api::Call;
use serde::de::IgnoredAny;
use tokio::sync::watch;

use crate::player::Player;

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
            if let Err(error) = api.call::<IgnoredAny>(call).await {
                tracing::debug!("[Player] taste write failed: {error}");
            }
            if let Some(player) = weak.upgrade() {
                player
                    .0
                    .taste
                    .send_modify(|count| *count = count.saturating_sub(1));
            }
        });
    }

    pub fn note_taste(&self, note: TasteNote) {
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
