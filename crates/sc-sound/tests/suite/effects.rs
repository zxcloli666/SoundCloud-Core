use crate::common;

use serde_json::json;

use common::{rig, settle};

#[tokio::test]
async fn a_preset_changes_the_speed_and_off_brings_it_back() {
    let (_dir, rig) = rig(true).await;
    rig.player.set_rate(1.1);

    rig.call("sound.select_effect", json!({ "preset": "slowed_reverb" }))
        .await;
    assert_eq!(rig.rate(), 0.85);
    let effects = rig.slice("sound.effects");
    assert_eq!(effects["active"], "slowed_reverb");
    assert_eq!(effects["reverb"], 0.45);
    assert_eq!(effects["room"], 0.75);

    rig.call("sound.select_effect", json!({ "preset": "bass" }))
        .await;
    assert_eq!(rig.rate(), 1.1);
    assert_eq!(rig.slice("sound.effects")["bass_db"], 8.0);

    rig.call("sound.select_effect", json!({ "preset": "off" }))
        .await;
    assert_eq!(rig.rate(), 1.1);
    let effects = rig.slice("sound.effects");
    assert_eq!(effects["enabled"], false);
    assert_eq!(effects["active"], "off");
}

#[tokio::test]
async fn toggle_turns_effects_on_and_gives_the_speed_back() {
    let (_dir, rig) = rig(true).await;
    rig.call("sound.toggle_effects", json!(null)).await;
    assert_eq!(rig.slice("sound.effects")["active"], "slowed_reverb");
    assert_eq!(rig.rate(), 0.85);

    rig.call("sound.toggle_effects", json!(null)).await;
    let effects = rig.slice("sound.effects");
    assert_eq!(effects["enabled"], false);
    assert_eq!(effects["preset"], "slowed_reverb");
    assert_eq!(rig.rate(), 1.0);
}

#[tokio::test]
async fn a_slider_makes_the_effect_custom() {
    let (_dir, rig) = rig(true).await;
    rig.call("sound.select_effect", json!({ "preset": "eight_d" }))
        .await;
    rig.call("sound.set_fx", json!({ "reverb": 0.3, "bass_db": 40 }))
        .await;
    let effects = rig.slice("sound.effects");
    assert_eq!(effects["preset"], "custom");
    assert_eq!(effects["active"], "custom");
    assert_eq!(effects["reverb"], 0.3);
    assert_eq!(effects["bass_db"], 12.0);
    assert_eq!(effects["eight_d"], true);
    assert_eq!(
        rig.fail("sound.set_fx", json!({ "echo": 1 })).await,
        "bad_args"
    );
}

#[tokio::test]
async fn without_star_only_off_goes_through() {
    let (_dir, rig) = rig(false).await;
    assert_eq!(
        rig.fail("sound.select_effect", json!({ "preset": "bass" }))
            .await,
        "premium"
    );
    assert_eq!(
        rig.fail("sound.toggle_effects", json!(null)).await,
        "premium"
    );
    assert_eq!(
        rig.fail("sound.set_fx", json!({ "reverb": 0.5 })).await,
        "premium"
    );
    assert_eq!(rig.rate(), 1.0);
    rig.call("sound.select_effect", json!({ "preset": "off" }))
        .await;
    let effects = rig.slice("sound.effects");
    assert_eq!(effects["locked"], true);
    assert_eq!(effects["active"], "off");
}

#[tokio::test]
async fn effects_lock_again_when_star_ends() {
    let (_dir, rig) = rig(true).await;
    rig.call("sound.select_effect", json!({ "preset": "bass" }))
        .await;
    assert_eq!(rig.slice("sound.tokens")["tokens"][0]["id"], "fx");

    rig.auth.logout().await;
    settle("effects lock", || {
        rig.slice("sound.effects")["locked"] == true
    })
    .await;
    let effects = rig.slice("sound.effects");
    assert_eq!(effects["active"], "off");
    assert_eq!(effects["preset"], "bass");
    assert_eq!(rig.slice("sound.tokens")["tokens"], json!([]));
}

#[tokio::test]
async fn reset_turns_everything_back() {
    let (_dir, rig) = rig(true).await;
    rig.player.set_rate(1.2);
    rig.call("sound.select_effect", json!({ "preset": "sped_up" }))
        .await;
    rig.call("sound.set_eq_band", json!({ "band": 2, "gain": 4 }))
        .await;
    rig.player.set_pitch_mode(sc_player::PitchMode::Manual);
    rig.player.set_pitch(3.0);
    settle("tokens show the change", || {
        rig.slice("sound.tokens")["changed"] == true
    })
    .await;

    rig.call("sound.reset", json!(null)).await;
    let now = rig.player.now();
    assert_eq!((now.rate, now.pitch), (1.0, 0.0));
    assert_eq!(rig.slice("sound.effects")["enabled"], false);
    assert_eq!(rig.slice("sound.eq")["enabled"], false);
    assert!(!rig.settings.get().eq_enabled);
    settle("tokens go quiet", || {
        rig.slice("sound.tokens")["tokens"] == json!([])
    })
    .await;
}

#[tokio::test]
async fn tokens_follow_the_effect_rate_and_loop() {
    let (_dir, rig) = rig(true).await;
    rig.play(&[1]);
    rig.call("sound.select_effect", json!({ "preset": "slowed_reverb" }))
        .await;
    settle("the effect token", || {
        rig.slice("sound.tokens")["tokens"] == json!([{ "id": "fx", "preset": "slowed_reverb" }])
    })
    .await;
    rig.player.set_rate(0.9);
    rig.player.ab_cycle(1.0);
    rig.call("sleep.start", json!({ "minutes": 30 })).await;
    settle("rate, sleep and loop tokens", || {
        let tokens = rig.slice("sound.tokens");
        tokens["tokens"]
            == json!([
                { "id": "fx", "preset": "slowed_reverb" },
                { "id": "sleep" },
                { "id": "rate", "rate": 0.9, "text": "0.9x" },
                { "id": "loop" },
            ])
            && tokens["speaks"] == true
            && tokens["changed"] == true
    })
    .await;
}

fn has_sleep_token(rig: &common::Rig) -> bool {
    rig.slice("sound.tokens")["tokens"]
        .as_array()
        .unwrap()
        .iter()
        .any(|token| token["id"] == "sleep")
}

#[tokio::test]
async fn the_sleep_token_follows_the_player_timer() {
    let (_dir, rig) = rig(false).await;
    assert!(!has_sleep_token(&rig));

    rig.call("sleep.start", json!({ "minutes": 15 })).await;
    settle("the token while a timer runs", || has_sleep_token(&rig)).await;
    rig.call("sleep.cancel", json!(null)).await;
    settle("no token after cancel", || !has_sleep_token(&rig)).await;

    rig.call("sleep.at_track_end", json!(null)).await;
    settle("the token for the track end", || has_sleep_token(&rig)).await;
    rig.player.sleep_start(5);
    rig.call("sleep.cancel", json!(null)).await;
    settle("no token again", || !has_sleep_token(&rig)).await;
}
