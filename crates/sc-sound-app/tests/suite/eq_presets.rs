use crate::common;

use sc_settings::EQ_CUSTOM_PRESET_LIMIT;
use serde_json::json;

use common::{rig, settle};

#[tokio::test]
async fn own_preset_names_are_trimmed_unique_and_limited() {
    let (_dir, rig) = rig(false).await;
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
async fn presets_are_named_in_the_app_language() {
    let (_dir, rig) = rig(false).await;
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
    let (_dir, rig) = rig(false).await;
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
    let (_dir, rig) = rig(false).await;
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
