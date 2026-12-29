use sc_model::Track;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::Deck;

pub const DECK_KEY: &str = "player.deck";
pub const NOTICE_EVENT: &str = "player.notice";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct PlayerDeck {
    pub file: Option<String>,
    pub copy: bool,
    pub loading: bool,
    pub duration: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum NoticeKind {
    LoadError,
    NoStream,
    FileDamaged,
    SkippedStuck,
    SkipHalted,
    SlowLoad,
    ServersDown,
    LocalMissing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct PlayerNotice {
    pub kind: NoticeKind,
    pub urn: String,
    pub title: String,
    pub detail: Option<String>,
}

impl Deck {
    pub(crate) fn notice(&self, kind: NoticeKind, track: &Track, detail: Option<String>) {
        tracing::info!(?kind, urn = %track.urn, "[Deck] notice");
        if matches!(kind, NoticeKind::NoStream | NoticeKind::FileDamaged) {
            std::sync::Arc::make_mut(&mut self.kit.player.inputs().profile)
                .unavailable(track.urn.clone());
        }
        self.notices.emit(&PlayerNotice {
            kind,
            urn: track.urn.clone(),
            title: track.title.clone(),
            detail,
        });
    }

    pub(crate) fn show(&self, view: PlayerDeck) {
        if self.view.read(|known| *known != view) {
            self.view.set(view);
        }
    }
}
