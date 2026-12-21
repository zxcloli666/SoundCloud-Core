pub(crate) mod cover;
mod create;
pub(crate) mod duplicates;
mod guard;
mod order;
pub(crate) mod pick;
mod playlist;
mod playlist_tracks;
pub(crate) mod rating;
pub(crate) mod tags;
mod track;
mod user_guard;

use std::collections::HashMap;

use sc_api::ApiError;
use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::edits::cover::CoverJob;
use crate::edits::guard::{PlaylistGuard, TrackGuard};
use crate::edits::order::PendingOrder;
use crate::edits::user_guard::UserGuard;

pub use create::Created;
pub use playlist_tracks::PlaylistPlace;
pub use track::TrackDetails;

pub(crate) const AWAITING_SYNC: &str = "awaiting_sync";
pub(crate) const EDIT_FAILED: &str = "edit_failed";
pub(crate) const NOT_SYNCED_YET: &str = "not_synced_yet";
pub(crate) const FAILED: &str = "failed";
const PLAYLIST_ANSWERED: [u16; 2] = [404, 409];
const KNOWN_CODES: [&str; 2] = [
    "playlist_revision_conflict",
    "playlist_track_not_in_catalog",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    #[default]
    Public,
    Private,
}

impl Visibility {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Private => "private",
        }
    }
}

#[derive(Default)]
pub(crate) struct Edits {
    pub orders: HashMap<String, PendingOrder>,
    pub order_undo: HashMap<String, Vec<String>>,
    pub playlist_guards: HashMap<String, PlaylistGuard>,
    pub track_guards: HashMap<String, TrackGuard>,
    pub user_guards: HashMap<String, UserGuard>,
    pub covers: HashMap<String, CoverJob>,
    pub aura: Option<(u64, Option<crate::pages::Aura>)>,
    pub seq: u64,
}

impl Edits {
    pub fn next(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }
}

impl crate::library::Library {
    pub(crate) fn forget_edits(&self) {
        let covers: Vec<String> = {
            let mut edits = self.edits();
            let covers = edits.covers.keys().cloned().collect();
            *edits = Edits::default();
            covers
        };
        for playlist in covers {
            self.drop_cover(&playlist);
        }
    }
}

pub(crate) fn playlist_error(error: &ApiError) -> RpcError {
    if error.refresh_pending() {
        return RpcError::new(AWAITING_SYNC, error.to_string());
    }
    let answered = error
        .status()
        .is_some_and(|status| PLAYLIST_ANSWERED.contains(&status));
    if !answered {
        return RpcError::new(FAILED, error.to_string());
    }
    let code = error
        .code()
        .filter(|code| KNOWN_CODES.contains(&code.as_str()))
        .unwrap_or_else(|| EDIT_FAILED.to_string());
    RpcError::new(code, error.to_string())
}

pub(crate) fn track_error(error: &ApiError) -> RpcError {
    let code = if error.status() == Some(404) {
        NOT_SYNCED_YET
    } else {
        FAILED
    };
    RpcError::new(code, error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(status: u16, body: &str) -> ApiError {
        ApiError::Status {
            status,
            body: body.into(),
            retry_after: None,
        }
    }

    #[test]
    fn a_playlist_error_names_what_the_user_sees() {
        let pending = status(503, r#"{"code":"playlist_refresh_pending"}"#);
        assert_eq!(playlist_error(&pending).code, AWAITING_SYNC);
        let conflict = status(409, r#"{"code":"playlist_revision_conflict"}"#);
        assert_eq!(playlist_error(&conflict).code, "playlist_revision_conflict");
        assert_eq!(playlist_error(&status(404, "{}")).code, EDIT_FAILED);
        assert_eq!(playlist_error(&status(500, "{}")).code, FAILED);
        assert_eq!(track_error(&status(404, "{}")).code, NOT_SYNCED_YET);
        assert_eq!(track_error(&status(502, "{}")).code, FAILED);
    }
}
