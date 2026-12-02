use std::fs;
use std::time::Duration;

use sc_settings::legacy::load_v27;
use sc_settings::{
    AUDIO_CACHE_OFF, CACHE_UNLIMITED, CrossfadeCurve, Language, LyricsHighlight, PlaylistPlace,
    RoomAccess, RoomCrossfade, SearchPlayback, SkipStuckAfterSec, StreamQuality, TrackSort,
    VideoKind, VideoPlace, YmImportOrder, open,
};
use sc_store::Store;
use serde_json::{Value, json};
use tempfile::tempdir;

fn migrate_to_v27(state: Value, version: u32) -> Value {
    let dir = tempdir().unwrap();
    let path = dir.path().join("sc-settings.json");
    let raw = serde_json::to_vec(&json!({ "state": state, "version": version })).unwrap();
    fs::write(&path, raw).unwrap();
    load_v27(&path).unwrap()
}

#[test]
fn migrate_v13_soundwave_diversity_to_mode() {
    let diverse = migrate_to_v27(json!({ "soundwaveDiversity": 0.75 }), 13);
    assert_eq!(diverse["soundwaveMode"], "diverse");
    assert!(diverse.get("soundwaveDiversity").is_none());

    let similar = migrate_to_v27(json!({ "soundwaveDiversity": 0.5 }), 13);
    assert_eq!(similar["soundwaveMode"], "similar");

    let kept = migrate_to_v27(
        json!({ "soundwaveDiversity": 0.9, "soundwaveMode": "similar" }),
        13,
    );
    assert_eq!(kept["soundwaveMode"], "similar");
}

#[test]
fn migrate_v19_normalizes_cache_limits() {
    let migrated = migrate_to_v27(
        json!({
            "audioCacheLimitMB": 1500,
            "imageCacheLimitMB": 300,
            "videoCacheLimitMB": 3000,
        }),
        19,
    );
    assert_eq!(migrated["audioCacheLimitMB"], 2048);
    assert_eq!(migrated["imageCacheLimitMB"], 512);
    assert_eq!(migrated["videoCacheLimitMB"], 4096);

    let off_and_unlimited = migrate_to_v27(
        json!({
            "audioCacheLimitMB": -50,
            "imageCacheLimitMB": -10,
            "videoCacheLimitMB": 0,
        }),
        19,
    );
    assert_eq!(off_and_unlimited["audioCacheLimitMB"], AUDIO_CACHE_OFF);
    assert_eq!(off_and_unlimited["imageCacheLimitMB"], CACHE_UNLIMITED);
    assert_eq!(off_and_unlimited["videoCacheLimitMB"], CACHE_UNLIMITED);

    let capped = migrate_to_v27(
        json!({
            "audioCacheLimitMB": 99999,
            "imageCacheLimitMB": 99999,
        }),
        19,
    );
    assert_eq!(capped["audioCacheLimitMB"], 8192);
    assert_eq!(capped["imageCacheLimitMB"], 4096);
}

#[test]
fn migrate_v20_high_quality_streaming_to_stream_quality() {
    let hq = migrate_to_v27(json!({ "highQualityStreaming": true }), 20);
    assert_eq!(hq["streamQuality"], "hq");
    assert!(hq.get("highQualityStreaming").is_none());

    let auto = migrate_to_v27(json!({ "highQualityStreaming": false }), 20);
    assert_eq!(auto["streamQuality"], "auto");

    let explicit = migrate_to_v27(
        json!({ "highQualityStreaming": true, "streamQuality": "uq" }),
        20,
    );
    assert_eq!(explicit["streamQuality"], "uq");
}

#[test]
fn migrate_v22_send_error_reports_default() {
    let defaulted = migrate_to_v27(json!({}), 22);
    assert_eq!(defaulted["sendErrorReports"], true);

    let null_rescued = migrate_to_v27(json!({ "sendErrorReports": null }), 22);
    assert_eq!(null_rescued["sendErrorReports"], true);

    let opted_out = migrate_to_v27(json!({ "sendErrorReports": false }), 22);
    assert_eq!(opted_out["sendErrorReports"], false);
}

#[test]
fn migrate_v23_hover_preview_during_playback_default() {
    let defaulted = migrate_to_v27(json!({}), 23);
    assert_eq!(defaulted["hoverPreviewDuringPlayback"], false);

    let null_rescued = migrate_to_v27(json!({ "hoverPreviewDuringPlayback": null }), 23);
    assert_eq!(null_rescued["hoverPreviewDuringPlayback"], false);

    let enabled = migrate_to_v27(json!({ "hoverPreviewDuringPlayback": true }), 23);
    assert_eq!(enabled["hoverPreviewDuringPlayback"], true);
}

#[test]
fn migrate_v24_deck_from_player() {
    let copied = migrate_to_v27(
        json!({
            "layouts": {
                "player": [
                    { "id": "lyrics", "hidden": false, "zone": "right" },
                    { "id": "queue", "hidden": true, "zone": "after" }
                ]
            }
        }),
        24,
    );
    assert_eq!(
        copied["layouts"]["deck"],
        json!([
            { "id": "lyrics", "hidden": false },
            { "id": "queue", "hidden": true }
        ])
    );

    let preserved = migrate_to_v27(
        json!({
            "layouts": {
                "player": [{ "id": "lyrics", "hidden": false }],
                "deck": [{ "id": "queue", "hidden": true }]
            }
        }),
        24,
    );
    assert_eq!(
        preserved["layouts"]["deck"],
        json!([{ "id": "queue", "hidden": true }])
    );
}

#[test]
fn migrate_v25_layouts_from_river() {
    let with_hidden = migrate_to_v27(
        json!({
            "riverHidden": ["deep_cuts", "top_artists"],
            "layouts": {
                "home": [
                    { "id": "river", "hidden": false },
                    { "id": "shelf", "hidden": false }
                ]
            }
        }),
        25,
    );
    assert!(with_hidden.get("riverHidden").is_none());
    assert_eq!(
        with_hidden["layouts"]["home"],
        json!([
            { "id": "river", "hidden": false },
            { "id": "moments", "hidden": false },
            { "id": "shelf", "hidden": false }
        ])
    );
    assert_eq!(
        with_hidden["layouts"]["stations"],
        json!([
            { "id": "wave", "hidden": false },
            { "id": "same_vibe", "hidden": false },
            { "id": "deep_cuts", "hidden": true },
            { "id": "adjacent", "hidden": false },
            { "id": "top_artists", "hidden": true },
            { "id": "fresh_drops", "hidden": false },
            { "id": "discover", "hidden": false }
        ])
    );

    let with_custom_and_moments = migrate_to_v27(
        json!({
            "riverHidden": ["custom", "moments", "same_vibe", "fresh_drops"],
            "layouts": {
                "home": [{ "id": "river", "hidden": false }]
            }
        }),
        25,
    );
    assert_eq!(
        with_custom_and_moments["layouts"]["home"],
        json!([{ "id": "river", "hidden": false }])
    );
    assert_eq!(
        with_custom_and_moments["layouts"]["stations"],
        json!([
            { "id": "wave", "hidden": false },
            { "id": "same_vibe", "hidden": false },
            { "id": "deep_cuts", "hidden": false },
            { "id": "adjacent", "hidden": false },
            { "id": "top_artists", "hidden": false },
            { "id": "fresh_drops", "hidden": true },
            { "id": "discover", "hidden": false }
        ])
    );
}

#[test]
fn migrate_v26_sound_from_buttons() {
    let merged = migrate_to_v27(
        json!({
            "layouts": {
                "player": [
                    { "id": "lyrics", "hidden": false, "zone": "right" },
                    { "id": "abLoop", "hidden": false },
                    { "id": "eq", "hidden": false, "zone": "right" },
                    { "id": "sleep", "hidden": true }
                ],
                "deck": [
                    { "id": "eq", "hidden": false, "zone": "left" },
                    { "id": "effects", "hidden": false }
                ]
            }
        }),
        26,
    );
    assert_eq!(
        merged["layouts"]["player"],
        json!([
            { "id": "lyrics", "hidden": false, "zone": "right" },
            { "id": "sound", "hidden": false, "zone": "after" }
        ])
    );
    assert_eq!(
        merged["layouts"]["deck"],
        json!([
            { "id": "sound", "hidden": false, "zone": "left" }
        ])
    );

    let unhides_existing_sound = migrate_to_v27(
        json!({
            "layouts": {
                "player": [
                    { "id": "sound", "hidden": true, "zone": "right" },
                    { "id": "eq", "hidden": false }
                ]
            }
        }),
        26,
    );
    assert_eq!(
        unhides_existing_sound["layouts"]["player"],
        json!([{ "id": "sound", "hidden": false, "zone": "right" }])
    );

    let all_hidden = migrate_to_v27(
        json!({
            "layouts": {
                "player": [
                    { "id": "eq", "hidden": true },
                    { "id": "sleep", "hidden": true },
                    { "id": "queue", "hidden": false }
                ]
            }
        }),
        26,
    );
    assert_eq!(
        all_hidden["layouts"]["player"],
        json!([{ "id": "queue", "hidden": false }])
    );
}

#[test]
fn migrate_full_chain_from_v13_to_v27() {
    let v27 = migrate_to_v27(
        json!({
            "soundwaveDiversity": 0.8,
            "audioCacheLimitMB": 2500,
            "imageCacheLimitMB": 600,
            "highQualityStreaming": true,
            "riverHidden": ["top_artists"],
            "layouts": {
                "home": [{ "id": "river", "hidden": false }],
                "player": [
                    { "id": "eq", "hidden": false },
                    { "id": "queue", "hidden": false }
                ]
            }
        }),
        13,
    );
    assert_eq!(v27["soundwaveMode"], "diverse");
    assert_eq!(v27["audioCacheLimitMB"], 3072);
    assert_eq!(v27["imageCacheLimitMB"], 1024);
    assert_eq!(v27["streamQuality"], "hq");
    assert_eq!(v27["sendErrorReports"], true);
    assert_eq!(v27["hoverPreviewDuringPlayback"], false);
    assert_eq!(
        v27["layouts"]["player"],
        json!([
            { "id": "sound", "hidden": false, "zone": "right" },
            { "id": "queue", "hidden": false }
        ])
    );
    assert_eq!(
        v27["layouts"]["deck"],
        json!([
            { "id": "sound", "hidden": false, "zone": "right" },
            { "id": "queue", "hidden": false }
        ])
    );
    assert_eq!(v27["layouts"]["home"][1]["id"], "moments");
}

#[test]
fn load_v27_handles_missing_broken_and_future_versions() {
    let dir = tempdir().unwrap();
    assert!(load_v27(&dir.path().join("missing.json")).is_none());

    let broken = dir.path().join("broken.json");
    fs::write(&broken, b"{not json").unwrap();
    assert!(load_v27(&broken).is_none());

    let future = dir.path().join("future.json");
    fs::write(&future, br#"{"state":{},"version":28}"#).unwrap();
    assert!(load_v27(&future).is_none());
}

#[tokio::test]
async fn real_shaped_v27_file_imports_once_and_never_touches_legacy_file() {
    let dir = tempdir().unwrap();
    let data_dir = dir.path();
    let state_dir = data_dir.join("state");
    let legacy_path = data_dir.join("sc-settings.json");

    let mut legacy_payload: Value = serde_json::from_str(
        r##"{
        "state": {
            "scheme": "white",
            "accentColor": "#22c55e",
            "bgPrimary": "#050e08",
            "themePreset": "forest",
            "perfMode": "medium",
            "perfModeUserSet": true,
            "perfProbed": true,
            "backgroundImage": "wall.jpg",
            "backgroundOpacity": 0.4,
            "backgroundDim": 0.2,
            "backgroundBlur": 8,
            "wallpaperRotation": true,
            "wallpaperRotationNames": ["a.jpg", "b.jpg"],
            "wallpaperRotationMinutes": 30,
            "wallpaperRotationOrder": "shuffle",
            "audioCacheLimitMB": 2500,
            "imageCacheLimitMB": 700,
            "hoverPreload": false,
            "hoverPreviewDuringPlayback": true,
            "language": "ru-RU",
            "eqEnabled": true,
            "eqGains": [15, 5, 0, -2, 3, 4, 1, 0, -15, 2],
            "eqPreset": "user-abc",
            "eqPreamp": -30,
            "eqCustomPresets": [
                {
                    "id": "user-abc",
                    "name": "  Late Night Bass Preset Exceeding Length  ",
                    "gains": [6, 4, 2, 0, 0, 0, -1, -2, -3, -4],
                    "preamp": -4.5
                }
            ],
            "normalizeVolume": false,
            "skipSilence": true,
            "streamQuality": "uq",
            "skipStuckAfterSec": 30,
            "crossfadeSec": 14.6,
            "crossfadeCurve": "smooth",
            "roomCrossfade": "mine",
            "roomAccess": "public",
            "autoplay": false,
            "playAltUploads": false,
            "searchPlayback": "similar",
            "sidebarCollapsed": true,
            "floatingComments": false,
            "startupPage": "library",
            "closeAction": "quit",
            "uiScale": 110,
            "appIcon": "vinyl",
            "miniPlayerOpacity": 0.7,
            "miniPlayerSolid": true,
            "trackColumns": { "plays": 72 },
            "pinnedPlaylists": [],
            "pinnedArtists": [],
            "discordRpcEnabled": false,
            "discordRpcMode": "artist",
            "discordRpcStatus": "app",
            "discordRpcShowButton": false,
            "discordRpcHidePaused": true,
            "discordRpcLyrics": true,
            "scrobbleEnabled": false,
            "scrobbleNowPlaying": false,
            "sendErrorReports": false,
            "obsEnabled": true,
            "obsServer": true,
            "obsPort": 49000,
            "obsTheme": "vinyl",
            "obsProgress": false,
            "obsHidePaused": true,
            "obsTxt": true,
            "obsTxtPath": "/tmp/np.txt",
            "obsTemplate": "{title}",
            "soundwaveLanguages": ["ru", " en ", "ru", ""],
            "soundwaveGenres": ["electronic", "ambient"],
            "soundwaveMode": "diverse",
            "soundwaveHideLiked": true,
            "soundwaveHideListened": false,
            "blockedKeywords": ["  Nightcore  ", "nightcore", "slowed   reverb"],
            "lyricsVisualizer": true,
            "videoEnabled": false,
            "videoUserSet": true,
            "videoOrder": ["loop"],
            "videoPlace": "cover",
            "videoCoverOpacity": 1.4,
            "videoOff": ["generated", "generated"],
            "videoCacheLimitMB": 1800,
            "lyricsHighlight": "line",
            "artistWaveCollapsed": true,
            "wallhavenApiKey": "secret",
            "globalHotkeysEnabled": true,
            "globalHotkeys": {
                "playPause": "Control+Alt+Space",
                "next": "Control+Alt+ArrowRight",
                "prev": "Control+Alt+ArrowLeft",
                "volumeUp": "Control+Alt+ArrowUp",
                "volumeDown": "Control+Alt+ArrowDown",
                "mute": "",
                "like": "",
                "seekForward": "",
                "seekBack": ""
            },
            "ymImportOrder": "oldest",
            "likesSort": "plays",
            "playlistSorts": {
                "soundcloud:playlists:1": "title",
                "soundcloud:playlists:2": "default"
            },
            "playlistPlace": "start",
            "showErrorToasts": false,
            "releaseNotifications": false,
            "interfaceFont": "inter",
            "customFontName": "",
            "customFontFile": "",
            "coverTint": true,
            "coverAccent": true,
            "customCss": "body{}",
            "customCssEnabled": false,
            "layouts": {
                "sidebar": [],
                "quick": [],
                "library": [],
                "home": [],
                "stations": [],
                "player": [],
                "deck": []
            },
            "liveBackground": false,
            "deckCoverOpacity": 0.8,
            "homeShelfTab": "history",
            "homeShelfOpen": false,
            "homeAside": "wave",
            "homeStation": "deep_cuts"
        },
        "version": 27
    }"##,
    )
    .unwrap();
    let raw_bytes = serde_json::to_vec_pretty(&legacy_payload).unwrap();
    fs::write(&legacy_path, &raw_bytes).unwrap();

    let v27 = load_v27(&legacy_path).unwrap();
    assert_eq!(v27["accentColor"], "#22c55e");
    assert_eq!(v27["obsPort"], 49000);
    assert_eq!(v27["appIcon"], "vinyl");

    let store = Store::new(&state_dir, tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(10));
    let doc = open(&store, Some(&legacy_path), None).unwrap();
    let imported = doc.get();

    assert_eq!(imported.audio_cache_limit_mb, 3072);
    assert_eq!(imported.image_cache_limit_mb, 1024);
    assert_eq!(imported.video_cache_limit_mb, 2048);
    assert!(!imported.hover_preload);
    assert!(imported.hover_preview_during_playback);
    assert_eq!(imported.language, Language::Ru);
    assert!(imported.eq_enabled);
    assert_eq!(
        imported.eq_gains,
        [12.0, 5.0, 0.0, -2.0, 3.0, 4.0, 1.0, 0.0, -12.0, 2.0]
    );
    assert_eq!(imported.eq_preset, "user-abc");
    assert_eq!(imported.eq_preamp, Some(-24.0));
    assert_eq!(imported.eq_custom_presets.len(), 1);
    assert_eq!(
        imported.eq_custom_presets[0].name,
        "Late Night Bass Preset E"
    );
    assert_eq!(imported.eq_custom_presets[0].preamp, Some(-4.5));
    assert!(!imported.normalize_volume);
    assert!(imported.skip_silence);
    assert_eq!(imported.stream_quality, StreamQuality::Uq);
    assert_eq!(imported.skip_stuck_after_sec, SkipStuckAfterSec::Sec30);
    assert_eq!(imported.crossfade_sec, 12);
    assert_eq!(imported.crossfade_curve, CrossfadeCurve::Smooth);
    assert_eq!(imported.room_crossfade, RoomCrossfade::Mine);
    assert_eq!(imported.room_access, RoomAccess::Public);
    assert!(!imported.autoplay);
    assert!(!imported.play_alt_uploads);
    assert_eq!(imported.search_playback, SearchPlayback::Similar);
    assert!(!imported.floating_comments);
    assert!(!imported.scrobble_enabled);
    assert!(!imported.scrobble_now_playing);
    assert!(!imported.send_error_reports);
    assert_eq!(imported.soundwave_languages, vec!["ru", "en"]);
    assert_eq!(imported.soundwave_genres, vec!["electronic", "ambient"]);
    assert!(imported.soundwave_hide_liked);
    assert!(!imported.soundwave_hide_listened);
    assert_eq!(
        imported.blocked_keywords,
        vec!["Nightcore", "slowed reverb"]
    );
    assert!(imported.lyrics_visualizer);
    assert_eq!(imported.lyrics_highlight, LyricsHighlight::Line);
    assert!(!imported.video_enabled);
    assert!(imported.video_user_set);
    assert_eq!(
        imported.video_order,
        vec![VideoKind::Loop, VideoKind::Clip, VideoKind::Generated]
    );
    assert_eq!(imported.video_place, VideoPlace::Cover);
    assert_eq!(imported.video_cover_opacity, 1.0);
    assert_eq!(imported.video_off, vec![VideoKind::Generated]);
    assert_eq!(imported.ym_import_order, YmImportOrder::Oldest);
    assert_eq!(imported.likes_sort, TrackSort::Plays);
    assert_eq!(imported.playlist_sorts.len(), 1);
    assert_eq!(
        imported.playlist_sorts.get("soundcloud:playlists:1"),
        Some(&TrackSort::Title)
    );
    assert_eq!(imported.playlist_place, PlaylistPlace::Start);
    assert!(!imported.show_error_toasts);
    assert!(!imported.release_notifications);

    doc.flush().await.unwrap();
    assert_eq!(fs::read(&legacy_path).unwrap(), raw_bytes);

    let saved_json: Value =
        serde_json::from_slice(&fs::read(state_dir.join("settings.json")).unwrap()).unwrap();
    assert_eq!(saved_json["version"], 1);
    assert!(saved_json["value"].get("soundwaveMode").is_none());
    assert!(saved_json["value"].get("obsPort").is_none());

    legacy_payload["state"]["language"] = json!("fr");
    fs::write(&legacy_path, serde_json::to_vec(&legacy_payload).unwrap()).unwrap();

    let reopened = open(&store, Some(&legacy_path), None).unwrap();
    assert_eq!(reopened.get().language, Language::Ru);
}
