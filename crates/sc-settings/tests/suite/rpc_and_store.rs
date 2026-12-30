use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sc_app::{App, Config, NoPicker, Opener, PortError, Ports, Window};
use sc_rpc::RpcError;
use sc_settings::{
    AUDIO_CACHE_OFF, CACHE_UNLIMITED, CrossfadeCurve, EqCustomPreset, Language, LyricsHighlight,
    PlaylistPlace, RoomAccess, RoomCrossfade, SLICE_KEY, SearchPlayback, Settings, SettingsHandle,
    SkipStuckAfterSec, StreamQuality, TrackSort, VideoKind, VideoPlace, YmImportOrder, register,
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
        picker: Arc::new(NoPicker),
    };
    let mut builder = App::builder(config, runtime, ports);
    let handle = register(&mut builder, &store, None).unwrap();
    let app = builder.build();
    (dir, app, handle)
}

#[tokio::test]
async fn patch_validates_clamps_and_normalizes_all_field_kinds() {
    let (_dir, app, handle) = test_app();

    let patch_body: Value = serde_json::from_str(
        r#"{
            "audio_cache_limit_mb": 1500,
            "image_cache_limit_mb": 600,
            "video_cache_limit_mb": -5,
            "hover_preload": false,
            "hover_preview_during_playback": true,
            "language": "ko",
            "normalize_volume": false,
            "skip_silence": true,
            "stream_quality": "hq",
            "skip_stuck_after_sec": 20,
            "crossfade_sec": 15.7,
            "crossfade_curve": "linear",
            "room_crossfade": "mine",
            "room_access": "public",
            "autoplay": false,
            "play_alt_uploads": false,
            "search_playback": "similar",
            "floating_comments": false,
            "scrobble_enabled": false,
            "scrobble_now_playing": false,
            "send_error_reports": false,
            "soundwave_languages": [" ru ", "en", "ru", ""],
            "soundwave_genres": ["rock", " rock ", ""],
            "soundwave_hide_liked": true,
            "soundwave_hide_listened": false,
            "soundwave_no_remixes": true,
            "track_trims": {
                "soundcloud:tracks:1": { "start_ms": 5000, "end_ms": 45000 },
                "soundcloud:tracks:2": { "start_ms": 5000, "end_ms": 5050 },
                "soundcloud:tracks:3": { "start_ms": 0 }
            },
            "liked_catalog_albums": [" alb-1 ", "alb-2", "alb-1", ""],
            "blocked_keywords": ["  Sped   Up ", "sped up", ""],
            "lyrics_visualizer": true,
            "lyrics_highlight": "line",
            "video_enabled": false,
            "video_app_background": false,
            "video_order": ["generated", "generated"],
            "video_place": "cover",
            "video_cover_opacity": -0.5,
            "video_off": ["clip", "clip"],
            "ym_import_order": "oldest",
            "likes_sort": "likes",
            "playlist_sorts": {
                "soundcloud:playlists:10": "duration",
                "soundcloud:playlists:11": "default"
            },
            "playlist_place": "start",
            "show_error_toasts": false,
            "release_notifications": false
        }"#,
    )
    .unwrap();
    let out = app.dispatch("settings.patch", patch_body).await.unwrap();

    let patched: Settings = serde_json::from_value(out).unwrap();
    assert_eq!(patched.audio_cache_limit_mb, 2048);
    assert_eq!(patched.image_cache_limit_mb, 1024);
    assert_eq!(patched.video_cache_limit_mb, CACHE_UNLIMITED);
    assert_eq!(patched.language, Language::Ko);
    assert_eq!(patched.stream_quality, StreamQuality::Hq);
    assert_eq!(patched.skip_stuck_after_sec, SkipStuckAfterSec::Sec20);
    assert_eq!(patched.crossfade_sec, 12);
    assert_eq!(patched.crossfade_curve, CrossfadeCurve::Linear);
    assert_eq!(patched.room_crossfade, RoomCrossfade::Mine);
    assert_eq!(patched.room_access, RoomAccess::Public);
    assert_eq!(patched.search_playback, SearchPlayback::Similar);
    assert_eq!(patched.soundwave_languages, vec!["ru", "en"]);
    assert_eq!(patched.soundwave_genres, vec!["rock"]);
    assert!(patched.soundwave_no_remixes);
    assert_eq!(patched.track_trims.len(), 1);
    assert_eq!(
        patched.track_trims.get("soundcloud:tracks:1"),
        Some(&sc_settings::TrackTrim {
            start_ms: Some(5000),
            end_ms: Some(45000),
        })
    );
    assert_eq!(patched.liked_catalog_albums, vec!["alb-1", "alb-2"]);
    assert_eq!(patched.blocked_keywords, vec!["Sped Up"]);
    assert_eq!(patched.lyrics_highlight, LyricsHighlight::Line);
    assert!(!patched.video_enabled);
    assert!(!patched.video_app_background);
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
                "audio_cache_limit_mb": -100,
                "crossfade_sec": -4,
                "video_cover_opacity": 1.8
            }),
        )
        .await
        .unwrap();
    let cleared: Settings = serde_json::from_value(cleared_preamp).unwrap();
    assert_eq!(cleared.audio_cache_limit_mb, AUDIO_CACHE_OFF);
    assert_eq!(cleared.crossfade_sec, 0);
    assert_eq!(cleared.video_cover_opacity, 1.0);
}

#[tokio::test]
async fn patch_rejects_invalid_values_and_unknown_fields_atomically() {
    let (_dir, app, handle) = test_app();
    let before = handle.get();

    let cases = [
        json!({ "unknown_field": true }),
        json!({ "language": "ja" }),
        json!({ "language": "ru-RU" }),
        json!({ "language": null }),
        json!({ "stream_quality": "lossless" }),
        json!({ "skip_stuck_after_sec": 15 }),
        json!({ "crossfade_curve": "exponential" }),
        json!({ "crossfade_sec": null }),
        json!({ "video_order": ["invalid"] }),
        json!({ "playlist_sorts": { "   ": "plays" } }),
        json!({ "autoplay": false, "skip_stuck_after_sec": 45 }),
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
            "crossfade_sec": 6,
            "autoplay": false,
            "likes_sort": "artist"
        }),
    )
    .await
    .unwrap();

    app.dispatch(
        "settings.reset",
        json!({ "keys": ["language", "crossfade_sec"] }),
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
async fn video_user_set_stays_as_sent_with_video_enabled() {
    let (_dir, app, handle) = test_app();
    app.dispatch(
        "settings.patch",
        json!({ "video_enabled": false, "video_user_set": false }),
    )
    .await
    .unwrap();
    assert!(!handle.get().video_enabled);
    assert!(!handle.get().video_user_set);
}

#[tokio::test]
async fn sound_fields_are_refused_with_a_hint_to_sound_methods() {
    let (_dir, app, handle) = test_app();
    let before = handle.get();
    let cases = [
        json!({ "eq_enabled": true }),
        json!({ "eq_gains": [1, 0, 0, 0, 0, 0, 0, 0, 0, 0] }),
        json!({ "eq_preset": "rock" }),
        json!({ "eq_preamp": -3 }),
        json!({ "eq_custom_presets": [] }),
        json!({ "autoplay": false, "eq_preset": "rock" }),
    ];
    for patch in cases {
        let err = app.dispatch("settings.patch", patch).await.unwrap_err();
        assert_eq!(err.code, RpcError::BAD_ARGS);
        assert!(err.message.contains("sound.*"), "{}", err.message);
        assert_eq!(handle.get(), before);
    }
    let err = app
        .dispatch(
            "settings.reset",
            json!({ "keys": ["autoplay", "eq_custom_presets"] }),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, RpcError::BAD_ARGS);
    assert!(err.message.contains("eq_custom_presets"), "{}", err.message);
    assert_eq!(handle.get(), before);
}

#[tokio::test]
async fn a_full_reset_leaves_the_sound_alone() {
    let (_dir, app, handle) = test_app();
    handle
        .update(|settings| {
            settings.eq_enabled = true;
            settings.eq_gains[0] = 6.0;
            settings.eq_preamp = Some(-2.0);
            settings.eq_custom_presets = vec![EqCustomPreset {
                id: "user-1".to_owned(),
                name: "Warm".to_owned(),
                gains: [0.0; 10],
                preamp: None,
            }];
            settings.eq_preset = "user-1".to_owned();
            settings.autoplay = false;
            Ok(())
        })
        .unwrap();
    let sound = handle.get();
    app.dispatch("settings.reset", Value::Null).await.unwrap();
    let reset = handle.get();
    assert!(reset.autoplay);
    assert_eq!(
        Settings {
            autoplay: false,
            ..reset
        },
        sound
    );
}

#[tokio::test]
async fn internal_writes_still_clamp_and_clean_the_sound() {
    let (_dir, _app, handle) = test_app();
    let (_, next) = handle
        .update(|settings| {
            settings.eq_gains = [20.0, -20.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, f64::NAN];
            settings.eq_preamp = Some(-40.0);
            settings.eq_custom_presets = vec![
                EqCustomPreset {
                    id: "user-1".to_owned(),
                    name: "  Warm  ".to_owned(),
                    gains: [20.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -20.0],
                    preamp: Some(12.0),
                },
                EqCustomPreset {
                    id: "user-1".to_owned(),
                    name: "Twin".to_owned(),
                    gains: [0.0; 10],
                    preamp: None,
                },
            ];
            settings.eq_preset = "doesNotExist".to_owned();
            Ok(())
        })
        .unwrap();
    assert_eq!(
        next.eq_gains,
        [12.0, -12.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
    );
    assert_eq!(next.eq_preamp, Some(-24.0));
    assert_eq!(next.eq_preset, "custom");
    assert_eq!(next.eq_custom_presets.len(), 1);
    assert_eq!(next.eq_custom_presets[0].name, "Warm");
    assert_eq!(next.eq_custom_presets[0].gains[0], 12.0);
    assert_eq!(next.eq_custom_presets[0].gains[9], -12.0);
    assert_eq!(next.eq_custom_presets[0].preamp, Some(6.0));
    assert_eq!(handle.get(), next);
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
        picker: Arc::new(NoPicker),
    };
    let mut builder = App::builder(config, runtime, ports);
    let handle = register(&mut builder, &store, None).unwrap();
    let app = builder.build();

    let snap = app.snapshot(&[SLICE_KEY.into()]).slices[0].clone();
    assert_eq!(snap.value["language"], "es");
    assert_eq!(snap.value["stream_quality"], "hq");
    assert_eq!(snap.value["crossfade_sec"], 4);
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
    assert_eq!(before.value["crossfade_sec"], 0);

    app.dispatch(
        "settings.patch",
        json!({
            "language": "tr",
            "crossfade_sec": 5,
            "stream_quality": "uq"
        }),
    )
    .await
    .unwrap();

    let after = app.store().get(SLICE_KEY).unwrap();
    assert!(after.version > before.version);
    assert_eq!(after.value["language"], "tr");
    assert_eq!(after.value["crossfade_sec"], 5);
    assert_eq!(after.value["stream_quality"], "uq");

    handle.flush().await.unwrap();

    let reopened_store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current());
    let reopened = sc_settings::open(&reopened_store, None, None).unwrap();
    assert_eq!(reopened.get().language, Language::Tr);
    assert_eq!(reopened.get().crossfade_sec, 5);
    assert_eq!(reopened.get().stream_quality, StreamQuality::Uq);

    let ts = app.typescript();
    assert!(ts.contains("\"settings.core\": Settings;"), "{ts}");
    assert!(
        ts.contains("export type SettingsPatch = Partial<Omit<Settings, \"eq_enabled\" | \"eq_gains\" | \"eq_preset\" | \"eq_preamp\" | \"eq_custom_presets\">>;"),
        "{ts}"
    );
    assert!(
        ts.contains("\"settings.patch\": { args: SettingsPatch, out: Settings };"),
        "{ts}"
    );
    assert!(
        ts.contains("export type ResetArgs = { keys?: Array<Exclude<keyof Settings, \"eq_enabled\" | \"eq_gains\" | \"eq_preset\" | \"eq_preamp\" | \"eq_custom_presets\">>, };"),
        "{ts}"
    );
    assert!(ts.contains("\"settings.reset\":"), "{ts}");
    assert!(!ts.contains("settings.set_eq_band"), "{ts}");
    assert!(!ts.contains("settings.save_eq_custom_preset"), "{ts}");
    assert!(ts.contains("audio_cache_limit_mb: number"), "{ts}");
    assert!(ts.contains("0 | 10 | 20 | 30 | 60"), "{ts}");
    assert!(!ts.contains("type SettingKey"), "{ts}");
    assert!(!ts.contains("homeStation"), "{ts}");
}

#[tokio::test]
async fn system_locale_sets_language_only_when_unset() {
    for (locale, expected) in [
        ("ru-RU", Language::Ru),
        ("tr_TR", Language::Tr),
        ("ko-KR", Language::Ko),
        ("pt-BR", Language::Pt),
        ("es-MX", Language::Es),
        ("fr-CA", Language::Fr),
        ("uk-UA", Language::Uk),
        ("de-DE", Language::De),
        ("ar-SA", Language::Ar),
        ("zh-CN", Language::Zh),
        ("zh_Hans", Language::Zh),
        ("ja-JP", Language::En),
    ] {
        let dir = tempdir().unwrap();
        let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current())
            .with_throttle(Duration::from_millis(20));
        let mut builder = App::builder(
            Config {
                version: "0.1.0".into(),
                data_dir: dir.path().join("data"),
                cache_dir: dir.path().join("cache"),
            },
            tokio::runtime::Handle::current(),
            Ports {
                window: Arc::new(NoopWindow),
                opener: Arc::new(NoopOpener),
                picker: Arc::new(NoPicker),
            },
        );
        let handle = register(&mut builder, &store, Some(locale)).unwrap();
        let app = builder.build();
        assert_eq!(handle.get().language, expected, "{locale}");
        assert_eq!(
            app.store().get(SLICE_KEY).unwrap().value["language"],
            expected.code()
        );
        handle.flush().await.unwrap();
    }

    let dir = tempdir().unwrap();
    let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(20));
    let mut builder = App::builder(
        Config {
            version: "0.1.0".into(),
            data_dir: dir.path().join("data"),
            cache_dir: dir.path().join("cache"),
        },
        tokio::runtime::Handle::current(),
        Ports {
            window: Arc::new(NoopWindow),
            opener: Arc::new(NoopOpener),
            picker: Arc::new(NoPicker),
        },
    );
    let handle = register(&mut builder, &store, Some("en-US")).unwrap();
    let app = builder.build();
    app.dispatch("settings.patch", json!({ "language": "en" }))
        .await
        .unwrap();
    handle.flush().await.unwrap();
    let err = app
        .dispatch("settings.patch", json!({ "homeStation": "wave" }))
        .await
        .unwrap_err();
    assert_eq!(err.code, RpcError::BAD_ARGS);

    let reopened_store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current());
    let reopened = sc_settings::open(&reopened_store, None, Some("ru-RU")).unwrap();
    assert_eq!(reopened.get().language, Language::En);

    let legacy_dir = tempdir().unwrap();
    let data = legacy_dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(
        data.join("sc-settings.json"),
        r#"{"state":{"autoplay":false},"version":27}"#,
    )
    .unwrap();
    let legacy_store = Store::new(
        legacy_dir.path().join("state"),
        tokio::runtime::Handle::current(),
    );
    let from_unset_legacy = sc_settings::open(
        &legacy_store,
        Some(&data.join("sc-settings.json")),
        Some("ko-KR"),
    )
    .unwrap();
    assert_eq!(from_unset_legacy.get().language, Language::Ko);

    let legacy_en_dir = tempdir().unwrap();
    let data_en = legacy_en_dir.path().join("data");
    std::fs::create_dir_all(&data_en).unwrap();
    std::fs::write(
        data_en.join("sc-settings.json"),
        r#"{"state":{"language":"en"},"version":27}"#,
    )
    .unwrap();
    let legacy_en_store = Store::new(
        legacy_en_dir.path().join("state"),
        tokio::runtime::Handle::current(),
    );
    let from_en_legacy = sc_settings::open(
        &legacy_en_store,
        Some(&data_en.join("sc-settings.json")),
        Some("ru-RU"),
    )
    .unwrap();
    assert_eq!(from_en_legacy.get().language, Language::En);
}
