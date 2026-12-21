use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::stored::Profile;

pub const STATE_KEY: &str = "scrobble.state";
pub const LIVE_KEY: &str = "scrobble.live";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename = "ScrobbleService")]
pub enum Service {
    Lastfm,
    Listenbrainz,
}

pub const SERVICES: [Service; 2] = [Service::Lastfm, Service::Listenbrainz];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(rename = "ScrobbleServiceStatus")]
pub struct ServiceStatus {
    pub available: bool,
    pub profile: Option<Profile>,
    #[ts(type = "number")]
    pub pending: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename = "LastfmAuthFailure")]
pub enum AuthFailure {
    Network,
    Refused,
    Failed,
    Timeout,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "phase", rename_all = "lowercase")]
#[ts(rename = "LastfmAuth")]
pub enum AuthPhase {
    #[default]
    Idle,
    Connecting,
    Waiting,
    Manual {
        url: String,
    },
    Error {
        failure: AuthFailure,
    },
}

impl AuthPhase {
    pub fn is_pending(&self) -> bool {
        matches!(self, Self::Waiting | Self::Manual { .. })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename = "ScrobbleErrorKind")]
pub enum ErrorKind {
    Session,
    Retry,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(rename = "ScrobbleError")]
pub struct LastError {
    pub service: Service,
    pub kind: ErrorKind,
    pub detail: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct ScrobbleStatus {
    pub lastfm: ServiceStatus,
    pub listenbrainz: ServiceStatus,
    #[serde(alias = "lastfmAuth")]
    pub lastfm_auth: AuthPhase,
    #[serde(alias = "lastError")]
    pub last_error: Option<LastError>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename = "ScrobblePhase")]
pub enum LivePhase {
    #[default]
    Idle,
    Listening,
    Scrobbled,
    Short,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(rename = "LiveScrobble")]
pub struct Live {
    pub urn: Option<String>,
    pub phase: LivePhase,
    pub played: u32,
    pub threshold: u32,
    pub sent: u32,
}
