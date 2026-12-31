use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sc_app::{App, Config, NoPicker, Opener, PortError, Ports, Window};
use sc_settings::{Settings, SettingsHandle, WAVE_SEED_LIMIT, WAVE_VIBE_MAX, WavePreset, register};
use sc_store::Store;
use serde_json::json;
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
fn wave_v2_defaults_and_legacy_json_compatibility() {
    let defaults = Settings::default();
    assert_eq!(defaults.soundwave_vibe, "");
    assert_eq!(defaults.soundwave_energy, 0.5);
    assert_eq!(defaults.soundwave_mood, 0.5);
    assert_eq!(defaults.soundwave_focus, 0.5);
    assert_eq!(defaults.soundwave_source_balance, 0.5);
    assert_eq!(defaults.soundwave_era, "all");
    assert_eq!(defaults.soundwave_duration, "all");
    assert_eq!(defaults.soundwave_vocals, "all");
    assert!(defaults.soundwave_exclude_genres.is_empty());
    assert!(defaults.soundwave_exclude_languages.is_empty());
    assert!(defaults.soundwave_avoid_tracks.is_empty());
    assert!(defaults.soundwave_avoid_artists.is_empty());
    assert_eq!(defaults.soundwave_cluster, None);

    let legacy: Settings = serde_json::from_str(
        r#"{
            "soundwave_discovery": 0.7,
            "soundwave_presets": [{
                "id": "old-1",
                "name": "Old Preset",
                "discovery": 0.8,
                "popularity": 0.3,
                "versions": "originals",
                "anchor": "recent"
            }]
        }"#,
    )
    .unwrap();
    assert_eq!(legacy.soundwave_vibe, "");
    assert_eq!(legacy.soundwave_energy, 0.5);
    assert_eq!(legacy.soundwave_mood, 0.5);
    assert_eq!(legacy.soundwave_focus, 0.5);
    assert_eq!(legacy.soundwave_source_balance, 0.5);
    assert_eq!(legacy.soundwave_era, "all");
    assert_eq!(legacy.soundwave_duration, "all");
    assert_eq!(legacy.soundwave_vocals, "all");
    assert!(legacy.soundwave_exclude_genres.is_empty());
    assert!(legacy.soundwave_exclude_languages.is_empty());
    assert!(legacy.soundwave_avoid_tracks.is_empty());
    assert!(legacy.soundwave_avoid_artists.is_empty());
    assert_eq!(legacy.soundwave_cluster, None);

    let preset: &WavePreset = &legacy.soundwave_presets[0];
    assert_eq!(preset.vibe, "");
    assert_eq!(preset.energy, 0.5);
    assert_eq!(preset.mood, 0.5);
    assert_eq!(preset.focus, 0.5);
    assert_eq!(preset.source_balance, 0.5);
    assert_eq!(preset.era, "all");
    assert_eq!(preset.duration, "all");
    assert_eq!(preset.vocals, "all");
    assert!(preset.exclude_genres.is_empty());
    assert!(preset.exclude_languages.is_empty());
    assert!(preset.avoid_tracks.is_empty());
    assert!(preset.avoid_artists.is_empty());
    assert_eq!(preset.cluster, None);
}

#[tokio::test]
async fn wave_v2_normalization_clamps_trims_and_caps() {
    let (_dir, app, handle) = test_app();
    let long_vibe = format!("  {}   {}  ", "a".repeat(80), "b".repeat(80));

    let out = app
        .dispatch(
            "settings.patch",
            json!({
                "soundwave_vibe": long_vibe,
                "soundwave_energy": 1.5,
                "soundwave_mood": -0.2,
                "soundwave_focus": 0.9,
                "soundwave_source_balance": 2.0,
                "soundwave_era": "fresh",
                "soundwave_duration": "medium",
                "soundwave_vocals": "instrumental",
                "soundwave_exclude_genres": [" rock ", "pop", "rock", ""],
                "soundwave_exclude_languages": [" ru ", "en", "ru"],
                "soundwave_avoid_tracks": [
                    { "id": "t1", "title": " T1 " },
                    { "id": "t1", "title": "Dup" },
                    { "id": "t2", "title": "T2" },
                    { "id": "t3", "title": "T3" }
                ],
                "soundwave_avoid_artists": [
                    { "id": "a1", "title": "A1" },
                    { "id": "a2", "title": "A2" },
                    { "id": "a3", "title": "A3" }
                ],
                "soundwave_cluster": 3
            }),
        )
        .await
        .unwrap();
    let patched: Settings = serde_json::from_value(out).unwrap();
    assert_eq!(patched.soundwave_vibe.chars().count(), WAVE_VIBE_MAX);
    assert!(!patched.soundwave_vibe.contains("  "));
    assert_eq!(patched.soundwave_energy, 1.0);
    assert_eq!(patched.soundwave_mood, 0.0);
    assert_eq!(patched.soundwave_focus, 0.9);
    assert_eq!(patched.soundwave_source_balance, 1.0);
    assert_eq!(patched.soundwave_era, "fresh");
    assert_eq!(patched.soundwave_duration, "medium");
    assert_eq!(patched.soundwave_vocals, "instrumental");
    assert_eq!(patched.soundwave_exclude_genres, vec!["rock", "pop"]);
    assert_eq!(patched.soundwave_exclude_languages, vec!["ru", "en"]);
    assert_eq!(
        patched.soundwave_avoid_tracks.len() + patched.soundwave_avoid_artists.len(),
        WAVE_SEED_LIMIT
    );
    assert_eq!(patched.soundwave_avoid_tracks.len(), 3);
    assert_eq!(patched.soundwave_avoid_artists.len(), 2);
    assert_eq!(patched.soundwave_cluster, Some(3));

    app.dispatch(
        "settings.patch",
        json!({
            "soundwave_era": "invalid",
            "soundwave_duration": "forever",
            "soundwave_vocals": "acapella",
            "soundwave_cluster": 4
        }),
    )
    .await
    .unwrap();
    let cleaned = handle.get();
    assert_eq!(cleaned.soundwave_era, "all");
    assert_eq!(cleaned.soundwave_duration, "all");
    assert_eq!(cleaned.soundwave_vocals, "all");
    assert_eq!(cleaned.soundwave_cluster, None);

    let (_, updated) = handle
        .update(|settings| {
            settings.soundwave_energy = f32::NAN;
            settings.soundwave_mood = f32::INFINITY;
            settings.soundwave_focus = f32::NEG_INFINITY;
            settings.soundwave_source_balance = f32::NAN;
            Ok(())
        })
        .unwrap();
    assert_eq!(updated.soundwave_energy, 0.5);
    assert_eq!(updated.soundwave_mood, 0.5);
    assert_eq!(updated.soundwave_focus, 0.5);
    assert_eq!(updated.soundwave_source_balance, 0.5);
}

#[tokio::test]
async fn wave_v2_presets_normalize_all_extended_fields_and_export_ts() {
    let (_dir, app, handle) = test_app();

    app.dispatch(
        "settings.patch",
        json!({
            "soundwave_presets": [{
                "id": "v2-1",
                "name": "Night Run",
                "vibe": "  cyber   night  ",
                "energy": 1.4,
                "mood": -0.5,
                "focus": 0.7,
                "source_balance": 0.3,
                "era": "classic",
                "duration": "short",
                "vocals": "vocal",
                "exclude_genres": [" metal ", "metal"],
                "exclude_languages": [" de ", ""],
                "avoid_tracks": [
                    { "id": "t1", "title": "T1" },
                    { "id": "t2", "title": "T2" },
                    { "id": "t3", "title": "T3" },
                    { "id": "t4", "title": "T4" }
                ],
                "avoid_artists": [
                    { "id": "a1", "title": "A1" },
                    { "id": "a2", "title": "A2" }
                ],
                "cluster": 5
            }]
        }),
    )
    .await
    .unwrap();

    let saved = handle.get().soundwave_presets;
    assert_eq!(saved.len(), 1);
    let preset = &saved[0];
    assert_eq!(preset.vibe, "cyber night");
    assert_eq!(preset.energy, 1.0);
    assert_eq!(preset.mood, 0.0);
    assert_eq!(preset.focus, 0.7);
    assert_eq!(preset.source_balance, 0.3);
    assert_eq!(preset.era, "classic");
    assert_eq!(preset.duration, "short");
    assert_eq!(preset.vocals, "vocal");
    assert_eq!(preset.exclude_genres, vec!["metal"]);
    assert_eq!(preset.exclude_languages, vec!["de"]);
    assert_eq!(preset.avoid_tracks.len(), 4);
    assert_eq!(preset.avoid_artists.len(), 1);
    assert_eq!(preset.cluster, None);

    let ts = app.typescript();
    assert!(ts.contains("soundwave_vibe: string"), "{ts}");
    assert!(ts.contains("soundwave_source_balance: number"), "{ts}");
    assert!(
        ts.contains("soundwave_exclude_genres: Array<string>"),
        "{ts}"
    );
    assert!(
        ts.contains("soundwave_avoid_tracks: Array<WaveSeedItem>"),
        "{ts}"
    );
    assert!(ts.contains("soundwave_cluster: number | null"), "{ts}");
}
