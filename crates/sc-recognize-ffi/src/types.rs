use sc_audio_fp::LevelFrame;

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RecognizeLevel {
    pub bands: Vec<f32>,
    pub rms: f32,
}

impl From<LevelFrame> for RecognizeLevel {
    fn from(frame: LevelFrame) -> Self {
        Self {
            bands: frame.bands.to_vec(),
            rms: frame.rms,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RecognizeProbe {
    pub attempt: u8,
    pub duration_ms: u32,
    pub shazam_uri: Option<String>,
    pub local_fp: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RecognizeProbeRequest {
    pub attempt: u8,
    pub duration_ms: u32,
    pub locale: String,
    pub shazam_uri: Option<String>,
    pub local_fp: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RecognizeTransportResponse {
    pub status: u16,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RecognizeClientConfig {
    pub locale: String,
    pub probe_schedule_ms: Vec<u32>,
    pub max_duration_ms: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, uniffi::Enum)]
pub enum RecognizeClientPhase {
    #[default]
    Idle,
    Listening,
    Matching,
    Matched,
    NoMatch,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RecognizeClientMatch {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub artwork_url: Option<String>,
    pub track_urn: Option<String>,
    pub offset_ms: Option<i32>,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RecognizeClientState {
    pub phase: RecognizeClientPhase,
    pub elapsed_ms: u32,
    pub attempt: u8,
    pub matched: Option<RecognizeClientMatch>,
    pub match_json: Option<String>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
}

impl Default for RecognizeClientState {
    fn default() -> Self {
        Self {
            phase: RecognizeClientPhase::Idle,
            elapsed_ms: 0,
            attempt: 0,
            matched: None,
            match_json: None,
            error_code: None,
            error_message: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum RecognizeClientEvent {
    State { state: RecognizeClientState },
    Level { level: RecognizeLevel },
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum RecognizeFfiError {
    #[error("failed to start runtime: {reason}")]
    Runtime { reason: String },
}
