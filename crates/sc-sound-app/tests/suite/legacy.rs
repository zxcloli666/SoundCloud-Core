use crate::common;

use serde_json::{Value, json};

use common::{open, urn, write_old};

fn old_sound(rate: f64, preset: &str, gains: [f64; 10], fx: Option<Value>) -> Value {
    let mut sound = json!({
        "rate": rate,
        "pitch": 0,
        "pitchMode": "auto",
        "eqEnabled": true,
        "eqGains": gains,
        "eqPreset": preset,
        "eqPreamp": null,
        "usedAt": 1_700_000_000_000u64,
    });
    if let Some(fx) = fx {
        sound["fx"] = fx;
    }
    sound
}

fn old_fx(preset: &str, enabled: bool, bass: f64) -> Value {
    json!({
        "enabled": enabled,
        "preset": preset,
        "restore": if enabled { json!({ "rate": 1.1, "pitchMode": "manual", "pitch": 2 }) } else { Value::Null },
        "reverb": 0,
        "room": 0.5,
        "eightD": false,
        "eightDHz": 0.15,
        "bassDb": bass,
    })
}

const BASS: [f64; 10] = [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
const VOCAL: [f64; 10] = [-2.0, -1.0, 0.0, 2.0, 4.0, 4.0, 3.0, 1.0, 0.0, -1.0];

#[tokio::test]
async fn the_old_effects_file_comes_over() {
    let dir = tempfile::tempdir().unwrap();
    write_old(dir.path(), "sc-effects.json", 1, old_fx("bass", true, 8.0));
    let rig = open(dir.path(), true).await;
    let fx = rig.sound.fx();
    assert!(fx.enabled);
    assert_eq!(fx.bass_db, 8.0);
    assert_eq!(fx.restore.map(|restore| restore.rate), Some(1.1));
    assert_eq!(rig.slice("sound.effects")["active"], "bass");
}

#[tokio::test]
async fn an_active_override_gives_the_global_sound_back_to_the_baseline() {
    let dir = tempfile::tempdir().unwrap();
    write_old(
        dir.path(),
        "sc-settings.json",
        27,
        json!({ "eqEnabled": true, "eqGains": VOCAL, "eqPreset": "vocal" }),
    );
    write_old(dir.path(), "sc-effects.json", 1, old_fx("bass", true, 8.0));
    write_old(
        dir.path(),
        "sc-track-sound.json",
        2,
        json!({
            "overrides": {
                urn(1): old_sound(0.9, "vocal", VOCAL, Some(old_fx("bass", true, 8.0))),
                urn(2): old_sound(1.5, "flat", [0.0; 10], Some(old_fx("off", false, 0.0))),
            },
            "active": {
                "urn": urn(1),
                "baseline": old_sound(1.0, "bassBoost", BASS, Some(old_fx("off", false, 0.0))),
            },
        }),
    );
    let rig = open(dir.path(), true).await;
    let global = rig.settings.get();
    assert_eq!(global.eq_preset, "bassBoost");
    assert_eq!(global.eq_gains, BASS);
    assert!(!rig.sound.fx().enabled);
    assert_eq!(rig.slice("sound.eq")["preset"], "bassBoost");

    rig.play(&[1, 2, 3]);
    rig.on_track(1).await;
    common::settle("the old override plays", || rig.rate() == 0.9).await;
    assert_eq!(rig.slice("sound.eq")["preset"], "vocal");
    assert_eq!(rig.slice("sound.effects")["active"], "bass");
    rig.player.next();
    common::settle("the second override", || rig.rate() == 1.5).await;
    assert_eq!(rig.slice("sound.effects")["enabled"], false);
    rig.player.next();
    common::settle("the baseline", || rig.rate() == 1.0).await;
    assert_eq!(rig.slice("sound.eq")["preset"], "bassBoost");
}

#[tokio::test]
async fn first_version_overrides_follow_the_global_effects() {
    let dir = tempfile::tempdir().unwrap();
    write_old(dir.path(), "sc-effects.json", 1, old_fx("bass", true, 8.0));
    write_old(
        dir.path(),
        "sc-track-sound.json",
        1,
        json!({
            "overrides": { urn(1): old_sound(1.25, "vocal", VOCAL, None) },
            "active": { "urn": urn(1), "baseline": old_sound(1.0, "flat", [0.0; 10], None) },
        }),
    );
    let rig = open(dir.path(), true).await;
    assert!(rig.sound.fx().enabled);
    assert_eq!(rig.settings.get().eq_preset, "flat");
    rig.play(&[1]);
    rig.on_track(1).await;
    common::settle("the old override plays", || rig.rate() == 1.25).await;
    assert_eq!(rig.slice("sound.effects")["active"], "bass");
    assert_eq!(rig.slice("sound.eq")["preset"], "vocal");
}

#[tokio::test]
async fn unknown_versions_and_broken_files_are_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    write_old(dir.path(), "sc-effects.json", 2, old_fx("bass", true, 8.0));
    write_old(
        dir.path(),
        "sc-track-sound.json",
        3,
        json!({ "overrides": { urn(1): old_sound(1.25, "vocal", VOCAL, None) } }),
    );
    let rig = open(dir.path(), true).await;
    assert!(!rig.sound.fx().enabled);
    rig.play(&[1]);
    rig.on_track(1).await;
    assert_eq!(rig.slice("sound.track")["saved"], false);

    let broken = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(broken.path().join("data")).unwrap();
    std::fs::write(broken.path().join("data/sc-effects.json"), "{not json").unwrap();
    std::fs::write(broken.path().join("data/sc-track-sound.json"), "[]").unwrap();
    let rig = open(broken.path(), true).await;
    assert!(!rig.sound.fx().enabled);
    assert_eq!(rig.slice("sound.eq")["preset"], "flat");
}

#[tokio::test]
async fn the_import_runs_once() {
    let dir = tempfile::tempdir().unwrap();
    write_old(dir.path(), "sc-effects.json", 1, old_fx("bass", true, 8.0));
    {
        let rig = open(dir.path(), true).await;
        rig.call("sound.select_effect", json!({ "preset": "off" }))
            .await;
        rig.sound.flush().await.unwrap();
    }
    let rig = open(dir.path(), true).await;
    assert!(!rig.sound.fx().enabled);
}
