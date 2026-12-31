use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sc_app::{App, Config, NoPicker, Opener, PortError, Ports, Window};
use sc_settings::{
    Settings, SettingsHandle, WAVE_PRESET_LIMIT, WAVE_SEED_LIMIT, WavePreset, WaveSeedItem,
    register,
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

#[test]
fn wave_constructor_defaults_and_legacy_deserialization() {
    let defaults = Settings::default();
    assert_eq!(defaults.soundwave_discovery, 0.5);
    assert_eq!(defaults.soundwave_popularity, 0.5);
    assert_eq!(defaults.soundwave_versions, "all");
    assert_eq!(defaults.soundwave_anchor, "library");
    assert!(defaults.soundwave_seed_tracks.is_empty());
    assert!(defaults.soundwave_seed_artists.is_empty());
    assert_eq!(defaults.soundwave_active_preset, None);
    assert!(defaults.soundwave_presets.is_empty());

    let legacy: Settings = serde_json::from_str(
        r#"{
            "language": "ru",
            "soundwave_languages": ["ru"],
            "soundwave_no_remixes": true
        }"#,
    )
    .unwrap();
    assert_eq!(legacy.soundwave_discovery, 0.5);
    assert_eq!(legacy.soundwave_popularity, 0.5);
    assert_eq!(legacy.soundwave_versions, "all");
    assert_eq!(legacy.soundwave_anchor, "library");
    assert!(legacy.soundwave_no_remixes);
    assert!(legacy.soundwave_seed_tracks.is_empty());
    assert!(legacy.soundwave_seed_artists.is_empty());
    assert_eq!(legacy.soundwave_active_preset, None);
    assert!(legacy.soundwave_presets.is_empty());
}

#[tokio::test]
async fn wave_settings_clamp_validate_and_sync_no_remixes() {
    let (_dir, app, handle) = test_app();

    let out = app
        .dispatch(
            "settings.patch",
            json!({
                "soundwave_discovery": 1.8,
                "soundwave_popularity": -0.4,
                "soundwave_versions": "originals",
                "soundwave_anchor": "recent",
                "soundwave_active_preset": "  night-mix  "
            }),
        )
        .await
        .unwrap();
    let patched: Settings = serde_json::from_value(out).unwrap();
    assert_eq!(patched.soundwave_discovery, 1.0);
    assert_eq!(patched.soundwave_popularity, 0.0);
    assert_eq!(patched.soundwave_versions, "originals");
    assert!(patched.soundwave_no_remixes);
    assert_eq!(patched.soundwave_anchor, "recent");
    assert_eq!(
        patched.soundwave_active_preset.as_deref(),
        Some("night-mix")
    );

    app.dispatch(
        "settings.patch",
        json!({
            "soundwave_versions": "originals",
            "soundwave_no_remixes": false
        }),
    )
    .await
    .unwrap();
    assert_eq!(handle.get().soundwave_versions, "originals");
    assert!(handle.get().soundwave_no_remixes);

    app.dispatch("settings.patch", json!({ "soundwave_no_remixes": false }))
        .await
        .unwrap();
    assert_eq!(handle.get().soundwave_versions, "all");
    assert!(!handle.get().soundwave_no_remixes);

    app.dispatch("settings.patch", json!({ "soundwave_no_remixes": true }))
        .await
        .unwrap();
    assert_eq!(handle.get().soundwave_versions, "no_remixes");
    assert!(handle.get().soundwave_no_remixes);

    app.dispatch(
        "settings.patch",
        json!({
            "soundwave_versions": "bogus",
            "soundwave_anchor": "nowhere",
            "soundwave_active_preset": "   "
        }),
    )
    .await
    .unwrap();
    let cleaned = handle.get();
    assert_eq!(cleaned.soundwave_versions, "all");
    assert!(!cleaned.soundwave_no_remixes);
    assert_eq!(cleaned.soundwave_anchor, "library");
    assert_eq!(cleaned.soundwave_active_preset, None);

    app.dispatch(
        "settings.patch",
        json!({ "soundwave_versions": "originals" }),
    )
    .await
    .unwrap();
    app.dispatch("settings.reset", json!({ "keys": ["soundwave_versions"] }))
        .await
        .unwrap();
    assert_eq!(handle.get().soundwave_versions, "all");
    assert!(!handle.get().soundwave_no_remixes);

    let (_, updated) = handle
        .update(|settings| {
            settings.soundwave_discovery = f32::NAN;
            settings.soundwave_popularity = f32::INFINITY;
            Ok(())
        })
        .unwrap();
    assert_eq!(updated.soundwave_discovery, 0.5);
    assert_eq!(updated.soundwave_popularity, 0.5);
}

#[tokio::test]
async fn wave_seeds_and_presets_enforce_dedup_and_caps() {
    let (_dir, app, handle) = test_app();

    let tracks = vec![
        json!({ "id": "  ", "title": "Empty" }),
        json!({ "id": "t1", "title": " Track 1 ", "artist": " Artist 1 ", "artwork_url": " https://a/1.jpg " }),
        json!({ "id": "t1", "title": "Dup" }),
        json!({ "id": "t2", "title": "Track 2" }),
        json!({ "id": "t3", "title": "Track 3" }),
    ];
    let artists = vec![
        json!({ "id": "", "title": "Empty Artist" }),
        json!({ "id": "a1", "title": "Artist 1" }),
        json!({ "id": "a1", "title": "Dup Artist" }),
        json!({ "id": "a2", "title": "Artist 2" }),
        json!({ "id": "a3", "title": "Artist 3" }),
    ];

    app.dispatch(
        "settings.patch",
        json!({
            "soundwave_anchor": "custom",
            "soundwave_seed_tracks": tracks,
            "soundwave_seed_artists": artists
        }),
    )
    .await
    .unwrap();

    let s = handle.get();
    assert_eq!(
        s.soundwave_seed_tracks.len() + s.soundwave_seed_artists.len(),
        WAVE_SEED_LIMIT
    );
    assert_eq!(
        s.soundwave_seed_tracks,
        vec![
            WaveSeedItem {
                id: "t1".into(),
                title: "Track 1".into(),
                artist: "Artist 1".into(),
                artwork_url: Some("https://a/1.jpg".into()),
            },
            WaveSeedItem {
                id: "t2".into(),
                title: "Track 2".into(),
                artist: String::new(),
                artwork_url: None,
            },
            WaveSeedItem {
                id: "t3".into(),
                title: "Track 3".into(),
                artist: String::new(),
                artwork_url: None,
            },
        ]
    );
    assert_eq!(
        s.soundwave_seed_artists
            .iter()
            .map(|a| a.id.as_str())
            .collect::<Vec<_>>(),
        vec!["a1", "a2"]
    );

    let mut presets: Vec<Value> = Vec::new();
    presets.push(json!({ "id": "   ", "name": "No ID" }));
    presets.push(json!({ "id": "empty-name", "name": "   " }));
    for i in 0..25 {
        presets.push(json!({
            "id": format!("p-{i}"),
            "name": format!("  Preset   {i}  "),
            "discovery": 2.5,
            "popularity": -1.0,
            "versions": if i == 0 { "originals" } else { "invalid" },
            "anchor": if i == 0 { "custom" } else { "bad" },
            "seed_tracks": [
                { "id": "t1", "title": "T1" },
                { "id": "t2", "title": "T2" },
                { "id": "t3", "title": "T3" },
                { "id": "t4", "title": "T4" },
                { "id": "t5", "title": "T5" },
                { "id": "t6", "title": "T6" }
            ],
            "seed_artists": [
                { "id": "a1", "title": "A1" }
            ],
            "languages": [" ru ", "en", "ru", ""],
            "genres": [" ambient ", "ambient"]
        }));
    }
    presets.push(json!({ "id": "p-0", "name": "Duplicate" }));

    app.dispatch("settings.patch", json!({ "soundwave_presets": presets }))
        .await
        .unwrap();

    let saved = handle.get().soundwave_presets;
    assert_eq!(saved.len(), WAVE_PRESET_LIMIT);
    let first: &WavePreset = &saved[0];
    assert_eq!(first.id, "p-0");
    assert_eq!(first.name, "Preset 0");
    assert_eq!(first.discovery, 1.0);
    assert_eq!(first.popularity, 0.0);
    assert_eq!(first.versions, "originals");
    assert_eq!(first.anchor, "custom");
    assert_eq!(first.seed_tracks.len(), WAVE_SEED_LIMIT);
    assert!(first.seed_artists.is_empty());
    assert_eq!(first.languages, vec!["ru", "en"]);
    assert_eq!(first.genres, vec!["ambient"]);
    assert!(first.hide_listened);
    assert!(!first.hide_liked);

    assert_eq!(saved[1].versions, "all");
    assert_eq!(saved[1].anchor, "library");

    let ts = app.typescript();
    assert!(ts.contains("WaveSeedItem"), "{ts}");
    assert!(ts.contains("WavePreset"), "{ts}");
    assert!(ts.contains("soundwave_discovery: number"), "{ts}");
    assert!(ts.contains("soundwave_presets: Array<WavePreset>"), "{ts}");
}
