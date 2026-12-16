mod codec;
mod enums;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::eq::DEFAULT_EQ_GAINS;
use crate::limits::DEFAULT_CACHE_LIMIT_MB;

pub use enums::{
    CrossfadeCurve, EqCustomPreset, Language, LyricsHighlight, PlaylistPlace, RoomAccess,
    RoomCrossfade, SearchPlayback, SkipStuckAfterSec, StreamQuality, TrackSort, VideoKind,
    VideoPlace, YmImportOrder,
};

pub const CROSSFADE_MAX_SEC: u8 = 12;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    #[serde(
        rename = "audioCacheLimitMB",
        deserialize_with = "codec::de_audio_cache_limit"
    )]
    pub audio_cache_limit_mb: i32,
    #[serde(
        rename = "imageCacheLimitMB",
        deserialize_with = "codec::de_image_cache_limit"
    )]
    pub image_cache_limit_mb: i32,
    #[serde(
        rename = "videoCacheLimitMB",
        deserialize_with = "codec::de_image_cache_limit"
    )]
    pub video_cache_limit_mb: i32,
    pub hover_preload: bool,
    pub hover_preview_during_playback: bool,
    pub language: Language,
    pub app_icon: String,
    pub eq_enabled: bool,
    #[serde(deserialize_with = "codec::de_eq_gains")]
    pub eq_gains: [f64; 10],
    pub eq_preset: String,
    #[serde(deserialize_with = "codec::de_opt_finite_f64")]
    pub eq_preamp: Option<f64>,
    pub eq_custom_presets: Vec<EqCustomPreset>,
    pub normalize_volume: bool,
    pub skip_silence: bool,
    pub stream_quality: StreamQuality,
    pub skip_stuck_after_sec: SkipStuckAfterSec,
    #[serde(deserialize_with = "codec::de_crossfade")]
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
    #[serde(deserialize_with = "codec::de_finite_f64")]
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
