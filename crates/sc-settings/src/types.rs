use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use ts_rs::TS;

use crate::eq::DEFAULT_EQ_GAINS;
use crate::limits::{
    DEFAULT_CACHE_LIMIT_MB, normalize_audio_cache_limit, normalize_image_cache_limit,
};

pub const CROSSFADE_MAX_SEC: u8 = 12;

fn de_crossfade<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u8, D::Error> {
    let value = f64::deserialize(deserializer)?;
    if !value.is_finite() {
        return Err(de::Error::custom("crossfadeSec must be finite"));
    }
    Ok((value + 0.5).floor().clamp(0.0, CROSSFADE_MAX_SEC as f64) as u8)
}

fn de_audio_cache_limit<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i32, D::Error> {
    let value = f64::deserialize(deserializer)?;
    if !value.is_finite() {
        return Err(de::Error::custom("audioCacheLimitMB must be finite"));
    }
    Ok(normalize_audio_cache_limit(value))
}

fn de_image_cache_limit<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i32, D::Error> {
    let value = f64::deserialize(deserializer)?;
    if !value.is_finite() {
        return Err(de::Error::custom("cache limit must be finite"));
    }
    Ok(normalize_image_cache_limit(value))
}

fn de_finite_f64<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    let value = f64::deserialize(deserializer)?;
    if !value.is_finite() {
        return Err(de::Error::custom("value must be finite"));
    }
    Ok(value)
}

fn de_opt_finite_f64<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<f64>, D::Error> {
    let value = Option::<f64>::deserialize(deserializer)?;
    if let Some(n) = value
        && !n.is_finite()
    {
        return Err(de::Error::custom("value must be finite"));
    }
    Ok(value)
}

fn de_eq_gains<'de, D: Deserializer<'de>>(deserializer: D) -> Result<[f64; 10], D::Error> {
    let gains = <[f64; 10]>::deserialize(deserializer)?;
    if gains.iter().any(|g| !g.is_finite()) {
        return Err(de::Error::custom("eq gain must be finite"));
    }
    Ok(gains)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    Ru,
    Tr,
    Ko,
    Pt,
    Es,
    Fr,
}

impl Language {
    pub const ALL: [Language; 7] = [
        Language::En,
        Language::Ru,
        Language::Tr,
        Language::Ko,
        Language::Pt,
        Language::Es,
        Language::Fr,
    ];

    pub fn parse_lossy(raw: &str) -> Self {
        let code = raw.trim().split(['-', '_']).next().unwrap_or_default();
        match code.to_ascii_lowercase().as_str() {
            "en" => Self::En,
            "ru" => Self::Ru,
            "tr" => Self::Tr,
            "ko" => Self::Ko,
            "pt" => Self::Pt,
            "es" => Self::Es,
            "fr" => Self::Fr,
            _ => Self::En,
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Ru => "ru",
            Self::Tr => "tr",
            Self::Ko => "ko",
            Self::Pt => "pt",
            Self::Es => "es",
            Self::Fr => "fr",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum StreamQuality {
    #[default]
    Auto,
    Sq,
    Hq,
    Uq,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, TS)]
#[ts(type = "0 | 10 | 20 | 30 | 60")]
pub enum SkipStuckAfterSec {
    #[default]
    Off,
    Sec10,
    Sec20,
    Sec30,
    Sec60,
}

impl SkipStuckAfterSec {
    pub const fn as_u16(self) -> u16 {
        match self {
            Self::Off => 0,
            Self::Sec10 => 10,
            Self::Sec20 => 20,
            Self::Sec30 => 30,
            Self::Sec60 => 60,
        }
    }

    pub const fn from_u64(value: u64) -> Option<Self> {
        match value {
            0 => Some(Self::Off),
            10 => Some(Self::Sec10),
            20 => Some(Self::Sec20),
            30 => Some(Self::Sec30),
            60 => Some(Self::Sec60),
            _ => None,
        }
    }
}

impl Serialize for SkipStuckAfterSec {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u16(self.as_u16())
    }
}

impl<'de> Deserialize<'de> for SkipStuckAfterSec {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = u64::deserialize(deserializer)?;
        Self::from_u64(value).ok_or_else(|| {
            de::Error::invalid_value(de::Unexpected::Unsigned(value), &"one of 0, 10, 20, 30, 60")
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum CrossfadeCurve {
    #[default]
    EqualPower,
    Linear,
    Smooth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum RoomCrossfade {
    Mine,
    #[default]
    Room,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum RoomAccess {
    #[default]
    Private,
    Public,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum SearchPlayback {
    Similar,
    #[default]
    Results,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum LyricsHighlight {
    #[default]
    Word,
    Line,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum VideoKind {
    Clip,
    Loop,
    Generated,
}

impl VideoKind {
    pub const ALL: [VideoKind; 3] = [VideoKind::Clip, VideoKind::Loop, VideoKind::Generated];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum VideoPlace {
    Cover,
    #[default]
    Background,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum TrackSort {
    #[default]
    Default,
    Reverse,
    Released,
    Plays,
    Likes,
    Reposts,
    Title,
    Artist,
    Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum PlaylistPlace {
    Start,
    #[default]
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum YmImportOrder {
    #[default]
    Newest,
    Oldest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EqCustomPreset {
    pub id: String,
    pub name: String,
    #[serde(deserialize_with = "de_eq_gains")]
    pub gains: [f64; 10],
    #[serde(default, deserialize_with = "de_opt_finite_f64")]
    pub preamp: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    #[serde(
        rename = "audioCacheLimitMB",
        deserialize_with = "de_audio_cache_limit"
    )]
    pub audio_cache_limit_mb: i32,
    #[serde(
        rename = "imageCacheLimitMB",
        deserialize_with = "de_image_cache_limit"
    )]
    pub image_cache_limit_mb: i32,
    #[serde(
        rename = "videoCacheLimitMB",
        deserialize_with = "de_image_cache_limit"
    )]
    pub video_cache_limit_mb: i32,
    pub hover_preload: bool,
    pub hover_preview_during_playback: bool,
    pub language: Language,
    pub app_icon: String,
    pub eq_enabled: bool,
    #[serde(deserialize_with = "de_eq_gains")]
    pub eq_gains: [f64; 10],
    pub eq_preset: String,
    #[serde(deserialize_with = "de_opt_finite_f64")]
    pub eq_preamp: Option<f64>,
    pub eq_custom_presets: Vec<EqCustomPreset>,
    pub normalize_volume: bool,
    pub skip_silence: bool,
    pub stream_quality: StreamQuality,
    pub skip_stuck_after_sec: SkipStuckAfterSec,
    #[serde(deserialize_with = "de_crossfade")]
    pub crossfade_sec: u8,
    pub crossfade_curve: CrossfadeCurve,
    pub room_crossfade: RoomCrossfade,
    pub room_access: RoomAccess,
    pub autoplay: bool,
    pub play_alt_uploads: bool,
    pub search_playback: SearchPlayback,
    pub floating_comments: bool,
    pub scrobble_enabled: bool,
    pub scrobble_now_playing: bool,
    pub send_error_reports: bool,
    pub soundwave_languages: Vec<String>,
    pub soundwave_genres: Vec<String>,
    pub soundwave_hide_liked: bool,
    pub soundwave_hide_listened: bool,
    pub blocked_keywords: Vec<String>,
    pub lyrics_visualizer: bool,
    pub lyrics_highlight: LyricsHighlight,
    pub video_enabled: bool,
    pub video_user_set: bool,
    pub video_order: Vec<VideoKind>,
    pub video_place: VideoPlace,
    #[serde(deserialize_with = "de_finite_f64")]
    pub video_cover_opacity: f64,
    pub video_off: Vec<VideoKind>,
    pub ym_import_order: YmImportOrder,
    pub likes_sort: TrackSort,
    pub playlist_sorts: BTreeMap<String, TrackSort>,
    pub playlist_place: PlaylistPlace,
    pub show_error_toasts: bool,
    pub release_notifications: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            audio_cache_limit_mb: DEFAULT_CACHE_LIMIT_MB,
            image_cache_limit_mb: DEFAULT_CACHE_LIMIT_MB,
            video_cache_limit_mb: DEFAULT_CACHE_LIMIT_MB,
            hover_preload: true,
            hover_preview_during_playback: false,
            language: Language::En,
            app_icon: "ember".to_owned(),
            eq_enabled: false,
            eq_gains: DEFAULT_EQ_GAINS,
            eq_preset: "flat".to_owned(),
            eq_preamp: None,
            eq_custom_presets: Vec::new(),
            normalize_volume: true,
            skip_silence: false,
            stream_quality: StreamQuality::Auto,
            skip_stuck_after_sec: SkipStuckAfterSec::Off,
            crossfade_sec: 0,
            crossfade_curve: CrossfadeCurve::EqualPower,
            room_crossfade: RoomCrossfade::Room,
            room_access: RoomAccess::Private,
            autoplay: true,
            play_alt_uploads: true,
            search_playback: SearchPlayback::Results,
            floating_comments: true,
            scrobble_enabled: true,
            scrobble_now_playing: true,
            send_error_reports: true,
            soundwave_languages: Vec::new(),
            soundwave_genres: Vec::new(),
            soundwave_hide_liked: false,
            soundwave_hide_listened: true,
            blocked_keywords: Vec::new(),
            lyrics_visualizer: false,
            lyrics_highlight: LyricsHighlight::Word,
            video_enabled: true,
            video_user_set: false,
            video_order: VideoKind::ALL.to_vec(),
            video_place: VideoPlace::Background,
            video_cover_opacity: 1.0,
            video_off: Vec::new(),
            ym_import_order: YmImportOrder::Newest,
            likes_sort: TrackSort::Default,
            playlist_sorts: BTreeMap::new(),
            playlist_place: PlaylistPlace::End,
            show_error_toasts: true,
            release_notifications: true,
        }
    }
}
