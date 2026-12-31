mod codec;
mod enums;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::eq::DEFAULT_EQ_GAINS;
use crate::limits::DEFAULT_CACHE_LIMIT_MB;
use crate::wave::{default_anchor, default_half, default_versions};

pub use crate::wave::{WavePreset, WaveSeedItem};

pub use enums::{
    CrossfadeCurve, EqCustomPreset, Language, LyricsHighlight, PlaylistPlace, RoomAccess,
    RoomCrossfade, SearchPlayback, SkipStuckAfterSec, StreamQuality, TrackSort, VideoKind,
    VideoPlace, YmImportOrder,
};

pub const CROSSFADE_MAX_SEC: u8 = 12;
pub const TRACK_TRIM_MIN_MS: u32 = 100;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct TrackTrim {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub start_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub end_ms: Option<u32>,
}

impl TrackTrim {
    pub fn normalized(self) -> Option<Self> {
        let start_ms = self.start_ms.filter(|ms| *ms > 0);
        let end_ms = self.end_ms.filter(|ms| *ms > 0);
        if let Some(end) = end_ms
            && end <= start_ms.unwrap_or(0).saturating_add(TRACK_TRIM_MIN_MS)
        {
            return None;
        }
        if start_ms.is_none() && end_ms.is_none() {
            return None;
        }
        Some(Self { start_ms, end_ms })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", default)]
pub struct Settings {
    #[serde(
        alias = "audioCacheLimitMB",
        deserialize_with = "codec::de_audio_cache_limit"
    )]
    pub audio_cache_limit_mb: i32,
    #[serde(
        alias = "imageCacheLimitMB",
        deserialize_with = "codec::de_image_cache_limit"
    )]
    pub image_cache_limit_mb: i32,
    #[serde(
        alias = "videoCacheLimitMB",
        deserialize_with = "codec::de_image_cache_limit"
    )]
    pub video_cache_limit_mb: i32,
    #[serde(alias = "hoverPreload")]
    pub hover_preload: bool,
    #[serde(alias = "hoverPreviewDuringPlayback")]
    pub hover_preview_during_playback: bool,
    pub language: Language,
    #[serde(alias = "appIcon")]
    pub app_icon: String,
    #[serde(alias = "eqEnabled")]
    pub eq_enabled: bool,
    #[serde(deserialize_with = "codec::de_eq_gains")]
    #[serde(alias = "eqGains")]
    pub eq_gains: [f64; 10],
    #[serde(alias = "eqPreset")]
    pub eq_preset: String,
    #[serde(deserialize_with = "codec::de_opt_finite_f64")]
    #[serde(alias = "eqPreamp")]
    pub eq_preamp: Option<f64>,
    #[serde(alias = "eqCustomPresets")]
    pub eq_custom_presets: Vec<EqCustomPreset>,
    #[serde(alias = "normalizeVolume")]
    pub normalize_volume: bool,
    #[serde(alias = "skipSilence")]
    pub skip_silence: bool,
    #[serde(alias = "streamQuality")]
    pub stream_quality: StreamQuality,
    #[serde(alias = "skipStuckAfterSec")]
    pub skip_stuck_after_sec: SkipStuckAfterSec,
    #[serde(deserialize_with = "codec::de_crossfade")]
    #[serde(alias = "crossfadeSec")]
    pub crossfade_sec: u8,
    #[serde(alias = "crossfadeCurve")]
    pub crossfade_curve: CrossfadeCurve,
    #[serde(alias = "roomCrossfade")]
    pub room_crossfade: RoomCrossfade,
    #[serde(alias = "roomAccess")]
    pub room_access: RoomAccess,
    pub autoplay: bool,
    #[serde(alias = "playAltUploads")]
    pub play_alt_uploads: bool,
    #[serde(alias = "searchPlayback")]
    pub search_playback: SearchPlayback,
    #[serde(alias = "floatingComments")]
    pub floating_comments: bool,
    #[serde(alias = "scrobbleEnabled")]
    pub scrobble_enabled: bool,
    #[serde(alias = "scrobbleNowPlaying")]
    pub scrobble_now_playing: bool,
    #[serde(alias = "sendErrorReports")]
    pub send_error_reports: bool,
    #[serde(alias = "soundwaveLanguages")]
    pub soundwave_languages: Vec<String>,
    #[serde(alias = "soundwaveGenres")]
    pub soundwave_genres: Vec<String>,
    #[serde(alias = "soundwaveHideLiked")]
    pub soundwave_hide_liked: bool,
    #[serde(alias = "soundwaveHideListened")]
    pub soundwave_hide_listened: bool,
    #[serde(alias = "soundwaveNoRemixes")]
    pub soundwave_no_remixes: bool,
    #[serde(default = "default_half", alias = "soundwaveDiscovery")]
    pub soundwave_discovery: f32,
    #[serde(default = "default_half", alias = "soundwavePopularity")]
    pub soundwave_popularity: f32,
    #[serde(default = "default_versions", alias = "soundwaveVersions")]
    pub soundwave_versions: String,
    #[serde(default = "default_anchor", alias = "soundwaveAnchor")]
    pub soundwave_anchor: String,
    #[serde(default, alias = "soundwaveSeedTracks")]
    pub soundwave_seed_tracks: Vec<WaveSeedItem>,
    #[serde(default, alias = "soundwaveSeedArtists")]
    pub soundwave_seed_artists: Vec<WaveSeedItem>,
    #[serde(default, alias = "soundwaveActivePreset")]
    pub soundwave_active_preset: Option<String>,
    #[serde(default, alias = "soundwavePresets")]
    pub soundwave_presets: Vec<WavePreset>,
    #[serde(alias = "blockedKeywords")]
    pub blocked_keywords: Vec<String>,
    #[serde(alias = "lyricsVisualizer")]
    pub lyrics_visualizer: bool,
    #[serde(alias = "lyricsHighlight")]
    pub lyrics_highlight: LyricsHighlight,
    #[serde(alias = "videoEnabled")]
    pub video_enabled: bool,
    #[serde(alias = "videoAppBackground")]
    pub video_app_background: bool,
    #[serde(alias = "videoUserSet")]
    pub video_user_set: bool,
    #[serde(alias = "videoOrder")]
    pub video_order: Vec<VideoKind>,
    #[serde(alias = "videoPlace")]
    pub video_place: VideoPlace,
    #[serde(deserialize_with = "codec::de_finite_f64")]
    #[serde(alias = "videoCoverOpacity")]
    pub video_cover_opacity: f64,
    #[serde(alias = "videoOff")]
    pub video_off: Vec<VideoKind>,
    #[serde(alias = "ymImportOrder")]
    pub ym_import_order: YmImportOrder,
    #[serde(alias = "likesSort")]
    pub likes_sort: TrackSort,
    #[serde(alias = "playlistSorts")]
    pub playlist_sorts: BTreeMap<String, TrackSort>,
    #[serde(alias = "playlistPlace")]
    pub playlist_place: PlaylistPlace,
    #[serde(alias = "trackTrims")]
    pub track_trims: BTreeMap<String, TrackTrim>,
    #[serde(alias = "likedCatalogAlbums")]
    pub liked_catalog_albums: Vec<String>,
    #[serde(alias = "showErrorToasts")]
    pub show_error_toasts: bool,
    #[serde(alias = "releaseNotifications")]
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
            soundwave_no_remixes: false,
            soundwave_discovery: default_half(),
            soundwave_popularity: default_half(),
            soundwave_versions: default_versions(),
            soundwave_anchor: default_anchor(),
            soundwave_seed_tracks: Vec::new(),
            soundwave_seed_artists: Vec::new(),
            soundwave_active_preset: None,
            soundwave_presets: Vec::new(),
            blocked_keywords: Vec::new(),
            lyrics_visualizer: false,
            lyrics_highlight: LyricsHighlight::Word,
            video_enabled: true,
            video_app_background: true,
            video_user_set: false,
            video_order: VideoKind::ALL.to_vec(),
            video_place: VideoPlace::Background,
            video_cover_opacity: 1.0,
            video_off: Vec::new(),
            ym_import_order: YmImportOrder::Newest,
            likes_sort: TrackSort::Default,
            playlist_sorts: BTreeMap::new(),
            playlist_place: PlaylistPlace::End,
            track_trims: BTreeMap::new(),
            liked_catalog_albums: Vec::new(),
            show_error_toasts: true,
            release_notifications: true,
        }
    }
}
