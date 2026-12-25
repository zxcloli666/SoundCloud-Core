use sc_settings::{VideoKind, VideoPlace};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const NOW_KEY: &str = "video.now";
pub const SYNC_KEY: &str = "video.sync";
pub const VIDEO_ROUTE: &str = "video";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(rename_all = "kebab-case")]
pub enum VideoHost {
    AppBackground,
    Moments,
    Room,
    PlayerCover,
    #[default]
    PlayerBackground,
    PlayerView,
}

impl VideoHost {
    pub const fn rank(self) -> u8 {
        match self {
            Self::AppBackground => 0,
            Self::Moments | Self::Room => 1,
            Self::PlayerCover | Self::PlayerBackground => 2,
            Self::PlayerView => 3,
        }
    }

    pub const fn fit(self) -> VideoFit {
        match self {
            Self::PlayerView => VideoFit::Contain,
            Self::AppBackground
            | Self::Moments
            | Self::Room
            | Self::PlayerCover
            | Self::PlayerBackground => VideoFit::Cover,
        }
    }

    pub const fn of_place(place: VideoPlace) -> Self {
        match place {
            VideoPlace::Cover => Self::PlayerCover,
            VideoPlace::Background => Self::PlayerBackground,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename_all = "lowercase")]
pub enum VideoFit {
    #[default]
    Cover,
    Contain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(rename_all = "kebab-case")]
pub enum VideoStatus {
    Off,
    NoCodec,
    #[default]
    None,
    Loading,
    Ready,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct VideoCurtain {
    pub shown: bool,
    pub opaque: bool,
    pub fade_ms: u32,
    pub cover_opacity: f64,
    pub loading: bool,
}

impl Default for VideoCurtain {
    fn default() -> Self {
        Self {
            shown: false,
            opaque: false,
            fade_ms: 0,
            cover_opacity: 1.0,
            loading: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct VideoNow {
    pub track: Option<String>,
    pub status: VideoStatus,
    pub kind: Option<VideoKind>,
    pub src: Option<String>,
    pub r#loop: bool,
    pub offset_ms: i64,
    pub place: VideoPlace,
    pub cover_opacity: f64,
    pub host: VideoHost,
    pub owner: Option<String>,
    pub fit: VideoFit,
    pub still: bool,
    pub curtain: VideoCurtain,
    pub h264: bool,
}

impl Default for VideoNow {
    fn default() -> Self {
        Self {
            track: None,
            status: VideoStatus::None,
            kind: None,
            src: None,
            r#loop: false,
            offset_ms: 0,
            place: VideoPlace::Background,
            cover_opacity: 1.0,
            host: VideoHost::PlayerBackground,
            owner: None,
            fit: VideoFit::Cover,
            still: false,
            curtain: VideoCurtain::default(),
            h264: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename_all = "lowercase")]
pub enum VideoSyncPhase {
    #[default]
    Idle,
    Waiting,
    Active,
    Ended,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct VideoSync {
    pub track: Option<String>,
    pub position_s: f64,
    pub at_ms: u64,
    pub rate: f64,
    pub playing: bool,
    pub seek_epoch: u64,
    pub phase: VideoSyncPhase,
}

impl Default for VideoSync {
    fn default() -> Self {
        Self {
            track: None,
            position_s: 0.0,
            at_ms: 0,
            rate: 1.0,
            playing: false,
            seek_epoch: 0,
            phase: VideoSyncPhase::Idle,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct VideoUrlArgs {
    pub url: String,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct VideoLimitArgs {
    pub limit_mb: u64,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct VideoReportArgs {
    pub track: String,
    pub position_s: f64,
    pub duration_s: Option<f64>,
    pub ready: bool,
    #[serde(default)]
    pub buffering: bool,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct VideoErrorArgs {
    pub track: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(rename_all = "snake_case", default)]
#[ts(rename_all = "snake_case")]
pub struct VideoRetryArgs {
    pub track: Option<String>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct VideoClaimArgs {
    pub id: String,
    pub host: VideoHost,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct VideoReleaseArgs {
    pub id: String,
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(rename_all = "snake_case", default)]
#[ts(rename_all = "snake_case")]
pub struct VideoEnvArgs {
    pub h264: Option<bool>,
    pub reduced_motion: Option<bool>,
}
