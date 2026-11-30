use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sc_app::{App, Config, Opener, PortError, Ports, Window};
use sc_rpc::RpcError;
use sc_settings::{
    AUDIO_CACHE_OFF, CACHE_UNLIMITED, CrossfadeCurve, EQ_CUSTOM_PRESET_LIMIT, Language,
    LyricsHighlight, PlaylistPlace, RoomAccess, RoomCrossfade, SLICE_KEY, SearchPlayback, Settings,
    SettingsHandle, SkipStuckAfterSec, StreamQuality, TrackSort, VideoKind, VideoPlace,
    YmImportOrder, register,
};
use sc_store::Store;
use serde_json::{Value, json};
use tempfile::tempdir;

struct NoopWindow;

impl Window for NoopWindow {
    fn minimize(&self) -> Result<(), PortError> {
        Ok(())
    }

    fn toggle_maximize(&self) -> Result<(), PortError> {
        Ok(())
    }

    fn close(&self) -> Result<(), PortError> {
        Ok(())
    }

    fn start_drag(&self) -> Result<(), PortError> {
        Ok(())
    }

    fn set_fullscreen(&self, _fullscreen: bool) -> Result<(), PortError> {
        Ok(())
    }

    fn is_fullscreen(&self) -> Result<bool, PortError> {
        Ok(false)
    }
}

struct NoopOpener;

impl Opener for NoopOpener {
    fn open_url(&self, _url: &str) -> Result<(), PortError> {
        Ok(())
    }

    fn reveal_path(&self, _path: &Path) -> Result<(), PortError> {
        Ok(())
    }
}

fn test_app() -> (tempfile::TempDir, App, SettingsHandle) {
    let dir = tempdir().unwrap();
    let runtime = tokio::runtime::Handle::current();
    let store = Store::new(dir.path().join("state"), runtime.clone())
        .with_throttle(Duration::from_millis(20));
    let config = Config {
        version: "0.1.0".into(),
        data_dir: dir.path().to_path_buf(),
        cache_dir: dir.path().join("cache"),
    };
    let ports = Ports {
        window: Arc::new(NoopWindow),
        opener: Arc::new(NoopOpener),
    };
    let mut builder = App::builder(config, runtime, ports);
    let handle = register(&mut builder, &store).unwrap();
    let app = builder.build();
    (dir, app, handle)
}

#[tokio::test]
async fn patch_validates_clamps_and_normalizes_all_field_kinds() {
    let (_dir, app, handle) = test_app();

    let patch_body: Value = serde_json::from_str(
        r#"{
            "audioCacheLimitMB": 1500,
            "imageCacheLimitMB": 600,
            "videoCacheLimitMB": -5,
            "hoverPreload": false,
            "hoverPreviewDuringPlayback": true,
            "language": "ko",
            "eqEnabled": true,
            "eqGains": [20, -20, 1.5, 0, 0, 0, 0, 0, 0, 6],
            "eqPreamp": -40,
            "normalizeVolume": false,
            "skipSilence": true,
            "streamQuality": "hq",
            "skipStuckAfterSec": 20,
            "crossfadeSec": 15.7,
            "crossfadeCurve": "linear",
            "roomCrossfade": "mine",
            "roomAccess": "public",
            "autoplay": false,
            "playAltUploads": false,
            "searchPlayback": "similar",
            "floatingComments": false,
            "scrobbleEnabled": false,
            "scrobbleNowPlaying": false,
            "sendErrorReports": false,
            "soundwaveLanguages": [" ru ", "en", "ru", ""],
            "soundwaveGenres": ["rock", " rock ", ""],
            "soundwaveHideLiked": true,
            "soundwaveHideListened": false,
            "blockedKeywords": ["  Sped   Up ", "sped up", ""],
            "lyricsVisualizer": true,
            "lyricsHighlight": "line",
            "videoEnabled": false,
            "videoOrder": ["generated", "generated"],
            "videoPlace": "cover",
            "videoCoverOpacity": -0.5,
            "videoOff": ["clip", "clip"],
            "ymImportOrder": "oldest",
            "likesSort": "likes",
            "playlistSorts": {
                "soundcloud:playlists:10": "duration",
                "soundcloud:playlists:11": "default"
            },
            "playlistPlace": "start",
            "showErrorToasts": false,
            "releaseNotifications": false
        }"#,
    )
    .unwrap();
    let out = app.dispatch("settings.patch", patch_body).await.unwrap();

    let patched: Settings = serde_json::from_value(out).unwrap();
    assert_eq!(patched.audio_cache_limit_mb, 2048);
    assert_eq!(patched.image_cache_limit_mb, 1024);
    assert_eq!(patched.video_cache_limit_mb, CACHE_UNLIMITED);
    assert_eq!(patched.language, Language::Ko);
    assert_eq!(
        patched.eq_gains,
        [12.0, -12.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 6.0]
    );
    assert_eq!(patched.eq_preset, "custom");
    assert_eq!(patched.eq_preamp, Some(-24.0));
    assert_eq!(patched.stream_quality, StreamQuality::Hq);
    assert_eq!(patched.skip_stuck_after_sec, SkipStuckAfterSec::Sec20);
    assert_eq!(patched.crossfade_sec, 12);
    assert_eq!(patched.crossfade_curve, CrossfadeCurve::Linear);
    assert_eq!(patched.room_crossfade, RoomCrossfade::Mine);
    assert_eq!(patched.room_access, RoomAccess::Public);
    assert_eq!(patched.search_playback, SearchPlayback::Similar);
    assert_eq!(patched.soundwave_languages, vec!["ru", "en"]);
    assert_eq!(patched.soundwave_genres, vec!["rock"]);
    assert_eq!(patched.blocked_keywords, vec!["Sped Up"]);
    assert_eq!(patched.lyrics_highlight, LyricsHighlight::Line);
    assert!(!patched.video_enabled);
    assert!(patched.video_user_set);
    assert_eq!(
        patched.video_order,
        vec![VideoKind::Generated, VideoKind::Clip, VideoKind::Loop]
    );
    assert_eq!(patched.video_place, VideoPlace::Cover);
    assert_eq!(patched.video_cover_opacity, 0.0);
    assert_eq!(patched.video_off, vec![VideoKind::Clip]);
    assert_eq!(patched.ym_import_order, YmImportOrder::Oldest);
    assert_eq!(patched.likes_sort, TrackSort::Likes);
    assert_eq!(patched.playlist_sorts.len(), 1);
    assert_eq!(
        patched.playlist_sorts.get("soundcloud:playlists:10"),
        Some(&TrackSort::Duration)
    );
    assert_eq!(patched.playlist_place, PlaylistPlace::Start);
    assert_eq!(handle.get(), patched);

    let cleared_preamp = app
        .dispatch(
            "settings.patch",
            json!({
                "audioCacheLimitMB": -100,
                "crossfadeSec": -4,
                "eqPreamp": null,
                "videoCoverOpacity": 1.8
            }),
        )
        .await
        .unwrap();
    let cleared: Settings = serde_json::from_value(cleared_preamp).unwrap();
    assert_eq!(cleared.audio_cache_limit_mb, AUDIO_CACHE_OFF);
    assert_eq!(cleared.crossfade_sec, 0);
    assert_eq!(cleared.eq_preamp, None);
    assert_eq!(cleared.video_cover_opacity, 1.0);
}

#[tokio::test]
async fn patch_rejects_invalid_values_and_unknown_fields_atomically() {
    let (_dir, app, handle) = test_app();
    let before = handle.get();

    let cases = [
        json!({ "unknownField": true }),
        json!({ "language": "de" }),
        json!({ "language": "ru-RU" }),
        json!({ "language": null }),
        json!({ "streamQuality": "lossless" }),
        json!({ "skipStuckAfterSec": 15 }),
        json!({ "crossfadeCurve": "exponential" }),
        json!({ "crossfadeSec": null }),
        json!({ "eqGains": [0, 0, 0] }),
        json!({ "eqPreset": "doesNotExist" }),
        json!({ "videoOrder": ["invalid"] }),
        json!({ "playlistSorts": { "   ": "plays" } }),
        json!({ "autoplay": false, "skipStuckAfterSec": 45 }),
    ];

    for bad in cases {
        let err = app.dispatch("settings.patch", bad).await.unwrap_err();
        assert_eq!(err.code, RpcError::BAD_ARGS);
        assert_eq!(handle.get(), before);
    }
}

#[tokio::test]
async fn reset_all_and_reset_keys() {
    let (_dir, app, handle) = test_app();

    app.dispatch(
        "settings.patch",
        json!({
            "language": "fr",
            "crossfadeSec": 6,
            "autoplay": false,
            "likesSort": "artist"
        }),
    )
    .await
    .unwrap();

    app.dispatch(
        "settings.reset",
        json!({ "keys": ["language", "crossfadeSec"] }),
    )
    .await
    .unwrap();
    let partial = handle.get();
    assert_eq!(partial.language, Language::En);
    assert_eq!(partial.crossfade_sec, 0);
    assert!(!partial.autoplay);
    assert_eq!(partial.likes_sort, TrackSort::Artist);

    let err = app
        .dispatch("settings.reset", json!({ "keys": ["notAKey"] }))
        .await
        .unwrap_err();
    assert_eq!(err.code, RpcError::BAD_ARGS);

    app.dispatch("settings.reset", Value::Null).await.unwrap();
    assert_eq!(handle.get(), Settings::default());

    app.dispatch("settings.patch", json!({ "autoplay": false }))
        .await
        .unwrap();
    app.dispatch("settings.reset", json!({})).await.unwrap();
    assert_eq!(handle.get(), Settings::default());
}

#[tokio::test]
async fn eq_actions_enforce_bounds_names_and_preset_limit() {
    let (_dir, app, handle) = test_app();

    app.dispatch("settings.apply_eq_preset", json!({ "id": "rock" }))
        .await
        .unwrap();
    assert_eq!(handle.get().eq_preset, "rock");
    assert_eq!(
        handle.get().eq_gains,
        [4.0, 3.0, 1.0, 0.0, -1.0, 0.0, 2.0, 3.0, 4.0, 4.0]
    );
    assert_eq!(handle.get().eq_preamp, None);

    let bad_preset = app
        .dispatch("settings.apply_eq_preset", json!({ "id": "nope" }))
        .await
        .unwrap_err();
    assert_eq!(bad_preset.code, RpcError::BAD_ARGS);

    app.dispatch("settings.set_eq_band", json!({ "index": 0, "gain": 99.0 }))
        .await
        .unwrap();
    assert_eq!(handle.get().eq_gains[0], 12.0);
    assert_eq!(handle.get().eq_preset, "custom");

    let bad_band = app
        .dispatch("settings.set_eq_band", json!({ "index": 10, "gain": 1.0 }))
        .await
        .unwrap_err();
    assert_eq!(bad_band.code, RpcError::BAD_ARGS);

    let empty_name = app
        .dispatch("settings.save_eq_custom_preset", json!({ "name": "   " }))
        .await
        .unwrap_err();
    assert_eq!(empty_name.code, RpcError::BAD_ARGS);

    app.dispatch("settings.patch", json!({ "eqPreamp": -3.5 }))
        .await
        .unwrap();
    let saved = app
        .dispatch(
            "settings.save_eq_custom_preset",
            json!({ "name": "  My Custom Preset 1234567890  " }),
        )
        .await
        .unwrap();
    let saved_id = saved["id"].as_str().unwrap().to_owned();
    assert_eq!(saved["name"], "My Custom Preset 1234567");
    assert_eq!(saved["preamp"], -3.5);
    assert_eq!(handle.get().eq_preset, saved_id);

    app.dispatch("settings.set_eq_band", json!({ "index": 1, "gain": -5.0 }))
        .await
        .unwrap();
    let updated = app
        .dispatch(
            "settings.save_eq_custom_preset",
            json!({ "name": "my custom preset 1234567" }),
        )
        .await
        .unwrap();
    assert_eq!(updated["id"], saved_id);
    assert_eq!(handle.get().eq_custom_presets.len(), 1);
    assert_eq!(handle.get().eq_custom_presets[0].gains[1], -5.0);

    app.dispatch("settings.apply_eq_preset", json!({ "id": "flat" }))
        .await
        .unwrap();
    assert_eq!(handle.get().eq_preamp, None);
    app.dispatch("settings.apply_eq_preset", json!({ "id": saved_id }))
        .await
        .unwrap();
    assert_eq!(handle.get().eq_preamp, Some(-3.5));
    assert_eq!(handle.get().eq_gains[1], -5.0);

    for i in 1..EQ_CUSTOM_PRESET_LIMIT {
        app.dispatch(
            "settings.save_eq_custom_preset",
            json!({ "name": format!("Preset {i}") }),
        )
        .await
        .unwrap();
    }
    assert_eq!(handle.get().eq_custom_presets.len(), EQ_CUSTOM_PRESET_LIMIT);

    let over_limit = app
        .dispatch(
            "settings.save_eq_custom_preset",
            json!({ "name": "Overflow" }),
        )
        .await
        .unwrap_err();
    assert_eq!(over_limit.code, RpcError::BAD_ARGS);

    let updated_at_cap = app
        .dispatch(
            "settings.save_eq_custom_preset",
            json!({ "name": "preset 1" }),
        )
        .await
        .unwrap();
    assert_eq!(updated_at_cap["name"], "preset 1");
    assert_eq!(handle.get().eq_custom_presets.len(), EQ_CUSTOM_PRESET_LIMIT);

    let active_id = handle.get().eq_preset;
    app.dispatch(
        "settings.delete_eq_custom_preset",
        json!({ "id": active_id }),
    )
    .await
    .unwrap();
    assert_eq!(handle.get().eq_preset, "custom");
    assert_eq!(
        handle.get().eq_custom_presets.len(),
        EQ_CUSTOM_PRESET_LIMIT - 1
    );
}

#[tokio::test]
async fn patch_custom_presets_validation_and_paired_fields() {
    let (_dir, app, handle) = test_app();

    app.dispatch(
        "settings.patch",
        json!({
            "videoEnabled": false,
            "videoUserSet": false,
            "eqGains": [4, 3, 1, 0, -1, 0, 2, 3, 4, 4],
            "eqPreset": "rock"
        }),
    )
    .await
    .unwrap();
    assert!(!handle.get().video_enabled);
    assert!(!handle.get().video_user_set);
    assert_eq!(handle.get().eq_preset, "rock");

    app.dispatch(
        "settings.patch",
        json!({
            "eqCustomPresets": [
                {
                    "id": "user-1",
                    "name": "  Warm  ",
                    "gains": [20, 0, 0, 0, 0, 0, 0, 0, 0, -20],
                    "preamp": 12
                }
            ],
            "eqPreset": "user-1"
        }),
    )
    .await
    .unwrap();
    assert_eq!(handle.get().eq_preset, "user-1");
    assert_eq!(handle.get().eq_custom_presets[0].name, "Warm");
    assert_eq!(handle.get().eq_custom_presets[0].gains[0], 12.0);
    assert_eq!(handle.get().eq_custom_presets[0].gains[9], -12.0);
    assert_eq!(handle.get().eq_custom_presets[0].preamp, Some(6.0));

    let dup_err = app
        .dispatch(
            "settings.patch",
            json!({
                "eqCustomPresets": [
                    { "id": "user-1", "name": "A", "gains": [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] },
                    { "id": "user-1", "name": "B", "gains": [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] }
                ]
            }),
        )
        .await
        .unwrap_err();
    assert_eq!(dup_err.code, RpcError::BAD_ARGS);

    app.dispatch("settings.reset", json!({ "keys": ["eqCustomPresets"] }))
        .await
        .unwrap();
    assert!(handle.get().eq_custom_presets.is_empty());
    assert_eq!(handle.get().eq_preset, "custom");
}

#[tokio::test]
async fn register_imports_legacy_file_from_data_dir_into_slice() {
    let dir = tempdir().unwrap();
    std::fs::write(
        dir.path().join("sc-settings.json"),
        serde_json::to_vec(&json!({
            "state": {
                "language": "es-MX",
                "highQualityStreaming": true,
                "crossfadeSec": 4
            },
            "version": 20
        }))
        .unwrap(),
    )
    .unwrap();

    let runtime = tokio::runtime::Handle::current();
    let store = Store::new(dir.path().join("state"), runtime.clone())
        .with_throttle(Duration::from_millis(20));
    let config = Config {
        version: "0.1.0".into(),
        data_dir: dir.path().to_path_buf(),
        cache_dir: dir.path().join("cache"),
    };
    let ports = Ports {
        window: Arc::new(NoopWindow),
        opener: Arc::new(NoopOpener),
    };
    let mut builder = App::builder(config, runtime, ports);
    let handle = register(&mut builder, &store).unwrap();
    let app = builder.build();

    let snap = app.snapshot(&[SLICE_KEY.into()]).slices[0].clone();
    assert_eq!(snap.value["language"], "es");
    assert_eq!(snap.value["streamQuality"], "hq");
    assert_eq!(snap.value["crossfadeSec"], 4);
    assert_eq!(handle.get().language, Language::Es);
    assert_eq!(handle.get().stream_quality, StreamQuality::Hq);
}

#[tokio::test]
async fn video_kind_and_playlist_sort_actions() {
    let (_dir, app, handle) = test_app();

    app.dispatch(
        "settings.set_video_kind_on",
        json!({ "kind": "generated", "on": false }),
    )
    .await
    .unwrap();
    app.dispatch(
        "settings.set_video_kind_on",
        json!({ "kind": "generated", "on": false }),
    )
    .await
    .unwrap();
    assert_eq!(handle.get().video_off, vec![VideoKind::Generated]);

    app.dispatch(
        "settings.set_video_kind_on",
        json!({ "kind": "generated", "on": true }),
    )
    .await
    .unwrap();
    assert!(handle.get().video_off.is_empty());

    app.dispatch(
        "settings.set_playlist_sort",
        json!({ "urn": "soundcloud:playlists:7", "sort": "released" }),
    )
    .await
    .unwrap();
    assert_eq!(
        handle.get().playlist_sorts.get("soundcloud:playlists:7"),
        Some(&TrackSort::Released)
    );

    app.dispatch(
        "settings.set_playlist_sort",
        json!({ "urn": "soundcloud:playlists:7", "sort": "default" }),
    )
    .await
    .unwrap();
    assert!(handle.get().playlist_sorts.is_empty());

    let bad_urn = app
        .dispatch(
            "settings.set_playlist_sort",
            json!({ "urn": "   ", "sort": "plays" }),
        )
        .await
        .unwrap_err();
    assert_eq!(bad_urn.code, RpcError::BAD_ARGS);
}

#[tokio::test]
async fn slice_updates_after_patch_and_doc_persists_after_flush() {
    let (dir, app, handle) = test_app();

    let before = app.snapshot(&[SLICE_KEY.into()]).slices[0].clone();
    assert_eq!(before.value["language"], "en");
    assert_eq!(before.value["crossfadeSec"], 0);

    app.dispatch(
        "settings.patch",
        json!({
            "language": "tr",
            "crossfadeSec": 5,
            "streamQuality": "uq"
        }),
    )
    .await
    .unwrap();

    let after = app.store().get(SLICE_KEY).unwrap();
    assert!(after.version > before.version);
    assert_eq!(after.value["language"], "tr");
    assert_eq!(after.value["crossfadeSec"], 5);
    assert_eq!(after.value["streamQuality"], "uq");

    handle.flush().await.unwrap();

    let reopened_store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current());
    let reopened = sc_settings::open(&reopened_store, None).unwrap();
    assert_eq!(reopened.get().language, Language::Tr);
    assert_eq!(reopened.get().crossfade_sec, 5);
    assert_eq!(reopened.get().stream_quality, StreamQuality::Uq);

    let ts = app.typescript();
    assert!(ts.contains("\"settings.core\": Settings;"), "{ts}");
    assert!(
        ts.contains("export type SettingsPatch = Partial<Settings>;"),
        "{ts}"
    );
    assert!(
        ts.contains("\"settings.patch\": { args: SettingsPatch, out: Settings };"),
        "{ts}"
    );
    assert!(
        ts.contains("export type ResetArgs = { keys?: Array<keyof Settings>, };"),
        "{ts}"
    );
    assert!(ts.contains("\"settings.reset\":"), "{ts}");
    assert!(ts.contains("\"settings.save_eq_custom_preset\":"), "{ts}");
    assert!(ts.contains("audioCacheLimitMB: number"), "{ts}");
    assert!(ts.contains("0 | 10 | 20 | 30 | 60"), "{ts}");
    assert!(!ts.contains("type SettingKey"), "{ts}");
}
