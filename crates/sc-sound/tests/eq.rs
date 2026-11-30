mod common;

use sc_settings::EQ_CUSTOM_PRESET_LIMIT;
use serde_json::json;

use common::{count, quiet, rig, settle};

#[tokio::test]
async fn the_equalizer_is_pushed_once_per_change() {
    let (rig, _dir) = rig(false).await;
    quiet(50).await;
    let mut changes = rig.app.store().bus().subscribe();

    rig.settings
        .update(|settings| {
            settings.eq_gains[0] = 3.0;
            Ok(())
        })
        .unwrap();
    quiet(100).await;
    assert_eq!(count(&mut changes, "sound.eq"), 1);
    assert_eq!(rig.slice("sound.eq")["gains"][0], 3.0);

    rig.call("settings.patch", json!({ "autoplay": false }))
        .await;
    quiet(100).await;
    assert_eq!(count(&mut changes, "sound.eq"), 0);

    rig.call("sound.set_eq_band", json!({ "band": 1, "gain": 2.3 }))
        .await;
    quiet(100).await;
    assert_eq!(count(&mut changes, "sound.eq"), 1);
    assert_eq!(rig.settings.get().eq_gains[1], 2.5);

    rig.call("sound.set_eq_band", json!({ "band": 1, "gain": 2.4 }))
        .await;
    quiet(100).await;
    assert_eq!(count(&mut changes, "sound.eq"), 0);
}

#[tokio::test]
async fn touching_a_band_turns_the_equalizer_on_and_makes_it_custom() {
    let (rig, _dir) = rig(false).await;
    let band = rig
        .call("sound.eq_pointer", json!({ "x": 0.42, "y": 0.25 }))
        .await;
    assert_eq!(band, 4);
    let eq = rig.slice("sound.eq");
    assert_eq!(eq["enabled"], true);
    assert_eq!(eq["preset"], "custom");
    assert_eq!(eq["gains"][4], 6.0);
    assert_eq!(eq["points"][4], json!({ "x": 0.45, "y": 0.25 }));
    assert!(eq["curve"].as_str().unwrap().starts_with("M0 50C"));

    let held = rig
        .call("sound.eq_pointer", json!({ "x": 0.9, "y": 1.0, "band": 4 }))
        .await;
    assert_eq!(held, 4);
    assert_eq!(rig.slice("sound.eq")["gains"][4], -12.0);
    assert_eq!(
        rig.fail("sound.set_eq_band", json!({ "band": 10, "gain": 1 }))
            .await,
        "bad_args"
    );
    rig.call("sound.set_eq_band", json!({ "band": 0, "gain": 99 }))
        .await;
    assert_eq!(rig.settings.get().eq_gains[0], 12.0);
    assert_eq!(rig.settings.get().eq_preset, "custom");
}

#[tokio::test]
async fn a_builtin_preset_brings_its_gains_and_the_auto_preamp() {
    let (rig, _dir) = rig(false).await;
    rig.call("sound.set_eq_preamp", json!({ "preamp": -3 }))
        .await;
    rig.call("sound.apply_eq_preset", json!({ "id": "rock" }))
        .await;
    let global = rig.settings.get();
    assert_eq!(global.eq_preset, "rock");
    assert_eq!(
        global.eq_gains,
        [4.0, 3.0, 1.0, 0.0, -1.0, 0.0, 2.0, 3.0, 4.0, 4.0]
    );
    assert_eq!(global.eq_preamp, None);
    assert_eq!(
        rig.fail("sound.apply_eq_preset", json!({ "id": "nope" }))
            .await,
        "bad_args"
    );
}

#[tokio::test]
async fn own_preset_names_are_trimmed_unique_and_limited() {
    let (rig, _dir) = rig(false).await;
    assert_eq!(
        rig.fail("sound.save_eq_preset", json!({ "name": "   " }))
            .await,
        "bad_args"
    );
    rig.call("sound.set_eq_preamp", json!({ "preamp": -3.5 }))
        .await;
    let saved = rig
        .call(
            "sound.save_eq_preset",
            json!({ "name": "  My Custom Preset 1234567890  " }),
        )
        .await;
    let id = saved["id"].as_str().unwrap().to_owned();
    assert_eq!(saved["name"], "My Custom Preset 1234567");
    assert_eq!(saved["preamp"], -3.5);

    rig.call("sound.set_eq_band", json!({ "band": 1, "gain": -5 }))
        .await;
    let updated = rig
        .call(
            "sound.save_eq_preset",
            json!({ "name": "my custom preset 1234567" }),
        )
        .await;
    assert_eq!(updated["id"], id);
    assert_eq!(updated["name"], "my custom preset 1234567");
    let presets = rig.settings.get().eq_custom_presets;
    assert_eq!(presets.len(), 1);
    assert_eq!(presets[0].gains[1], -5.0);

    for i in 1..EQ_CUSTOM_PRESET_LIMIT {
        rig.call(
            "sound.save_eq_preset",
            json!({ "name": format!("Preset {i}") }),
        )
        .await;
    }
    assert_eq!(
        rig.fail("sound.save_eq_preset", json!({ "name": "Overflow" }))
            .await,
        "bad_args"
    );
    let at_cap = rig
        .call("sound.save_eq_preset", json!({ "name": "preset 1" }))
        .await;
    assert_eq!(at_cap["name"], "preset 1");
    assert_eq!(
        rig.settings.get().eq_custom_presets.len(),
        EQ_CUSTOM_PRESET_LIMIT
    );
    assert_eq!(rig.settings.get().eq_preset, at_cap["id"]);
}

#[tokio::test]
async fn the_preamp_turns_the_equalizer_on_and_shows_clipping() {
    let (rig, _dir) = rig(false).await;
    rig.call("sound.apply_eq_preset", json!({ "id": "bassDestroyer" }))
        .await;
    let eq = rig.slice("sound.eq");
    assert_eq!(eq["preamp"], json!(null));
    assert_eq!(eq["clipping"], false);
    let safe = eq["autoPreamp"].as_f64().unwrap();
    assert!(safe < 0.0);

    rig.call("sound.set_eq_enabled", json!({ "on": false }))
        .await;
    rig.call("sound.set_eq_preamp", json!({ "preamp": 50 }))
        .await;
    let eq = rig.slice("sound.eq");
    assert_eq!(eq["enabled"], true);
    assert_eq!(eq["preamp"], 6.0);
    assert_eq!(eq["clipping"], true);
    assert_eq!(eq["preset"], "bassDestroyer");

    rig.call("sound.set_eq_preamp", json!({ "preamp": null }))
        .await;
    assert_eq!(rig.slice("sound.eq")["preamp"], json!(null));
    assert_eq!(rig.slice("sound.eq")["changed"], true);
    rig.call("sound.reset_eq", json!(null)).await;
    let eq = rig.slice("sound.eq");
    assert_eq!(eq["preset"], "flat");
    assert_eq!(eq["changed"], false);
    assert_eq!(eq["enabled"], true);
}

#[tokio::test]
async fn presets_are_named_in_the_app_language() {
    let (rig, _dir) = rig(false).await;
    let presets = rig.slice("sound.presets");
    assert_eq!(
        presets["items"][1],
        json!({ "id": "bassBoost", "name": "Bass Boost", "own": false })
    );
    rig.call("settings.patch", json!({ "language": "ru" }))
        .await;
    settle("russian names", || {
        rig.slice("sound.presets")["items"][1]["name"] == "Бас+"
    })
    .await;
    rig.call("settings.patch", json!({ "language": "ko" }))
        .await;
    settle("korean names", || {
        rig.slice("sound.presets")["items"][2]["name"] == "서브우퍼"
    })
    .await;
}

#[tokio::test]
async fn an_own_preset_is_saved_picked_and_deleted() {
    let (rig, _dir) = rig(false).await;
    rig.call("sound.set_eq_band", json!({ "band": 0, "gain": 7 }))
        .await;
    rig.call("sound.set_eq_preamp", json!({ "preamp": -4 }))
        .await;
    let saved = rig
        .call("sound.save_eq_preset", json!({ "name": "  Mine  " }))
        .await;
    assert_eq!(saved["name"], "Mine");
    let id = saved["id"].as_str().unwrap().to_owned();
    assert_eq!(rig.slice("sound.eq")["preset"], id);
    assert_eq!(rig.settings.get().eq_preset, id);
    let own = rig.slice("sound.presets")["items"][11].clone();
    assert_eq!(own, json!({ "id": id, "name": "Mine", "own": true }));

    rig.call("sound.apply_eq_preset", json!({ "id": "rock" }))
        .await;
    rig.call("sound.apply_eq_preset", json!({ "id": id })).await;
    let eq = rig.slice("sound.eq");
    assert_eq!(eq["gains"][0], 7.0);
    assert_eq!(eq["preamp"], -4.0);

    rig.call("sound.delete_eq_preset", json!({ "id": id }))
        .await;
    assert_eq!(rig.slice("sound.eq")["preset"], "custom");
    assert_eq!(
        rig.slice("sound.presets")["items"]
            .as_array()
            .unwrap()
            .len(),
        11
    );
    assert_eq!(
        rig.fail("sound.apply_eq_preset", json!({ "id": id })).await,
        "bad_args"
    );
}

#[tokio::test]
async fn an_own_preset_saved_on_a_remembered_track_takes_that_track_sound() {
    let (rig, _dir) = rig(false).await;
    rig.play(&[1]);
    rig.on_track(1).await;
    rig.call("sound.remember", json!(null)).await;
    rig.call("sound.set_eq_band", json!({ "band": 9, "gain": -6 }))
        .await;
    let saved = rig
        .call("sound.save_eq_preset", json!({ "name": "Track" }))
        .await;
    assert_eq!(saved["gains"][9], -6.0);
    assert_eq!(rig.slice("sound.eq")["preset"], saved["id"]);
    let global = rig.settings.get();
    assert_eq!(global.eq_gains[9], 0.0);
    assert_eq!(global.eq_preset, "flat");
    assert_eq!(global.eq_custom_presets.len(), 1);
}

#[tokio::test]
async fn an_apo_text_comes_in_and_goes_out() {
    let (rig, _dir) = rig(false).await;
    let imported = rig
        .call(
            "sound.import_eq",
            json!({ "text": "Preamp: -3 dB\nFilter 1: ON PK Fc 1000 Hz Gain 4 dB Q 1.41\n" }),
        )
        .await;
    assert_eq!(imported["preamp"], -3.0);
    assert_eq!(imported["used"], 1);
    let eq = rig.slice("sound.eq");
    assert_eq!(eq["enabled"], true);
    assert_eq!(eq["preset"], "custom");
    assert_eq!(eq["preamp"], -3.0);
    assert!(eq["gains"][5].as_f64().unwrap() > 2.0);

    let apo = rig
        .call("sound.export_eq", json!({ "format": "apo" }))
        .await;
    assert!(apo.as_str().unwrap().contains("Preamp: -3"), "{apo}");
    assert_eq!(
        rig.fail("sound.import_eq", json!({ "text": "hello" }))
            .await,
        "no_filters"
    );
}

#[tokio::test]
async fn the_catalog_lists_effects_ranges_and_bands() {
    let (rig, _dir) = rig(false).await;
    let catalog = rig.slice("sound.catalog");
    let effects: Vec<_> = catalog["effects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|scene| scene["preset"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        effects,
        ["off", "slowedReverb", "spedUp", "eightD", "bass", "custom"]
    );
    assert_eq!(catalog["effects"][1]["rate"], 0.85);
    assert_eq!(catalog["effects"][1]["reverb"], 0.45);
    assert_eq!(catalog["effects"][0]["room"], 0.5);
    assert_eq!(
        catalog["fxRanges"]["bassDb"],
        json!({ "min": 0.0, "max": 12.0, "step": 0.5 })
    );
    assert_eq!(
        catalog["eq"]["bands"][5],
        json!({ "hz": 1000, "label": "1K" })
    );
    assert_eq!(catalog["eq"]["customLimit"], 20);
}
