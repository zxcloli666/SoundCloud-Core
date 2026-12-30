use crate::common;

use serde_json::json;

use common::{open, rig, settle, urn};

#[tokio::test]
async fn a_remembered_track_brings_its_sound_back_and_others_get_the_baseline() {
    let (_dir, rig) = rig(true).await;
    rig.player.set_rate(1.2);
    rig.call("sound.apply_eq_preset", json!({ "id": "bassBoost" }))
        .await;
    rig.play(&[1, 2, 3]);
    rig.on_track(1).await;

    rig.call("sound.remember", json!(null)).await;
    assert_eq!(rig.slice("sound.track")["saved"], true);
    rig.player.set_rate(0.8);
    rig.call("sound.apply_eq_preset", json!({ "id": "vocal" }))
        .await;
    rig.call("sound.select_effect", json!({ "preset": "bass" }))
        .await;
    rig.heard(0.8).await;
    assert_eq!(rig.settings.get().eq_preset, "bassBoost");

    rig.player.next();
    settle("the baseline comes back", || rig.rate() == 1.2).await;
    assert_eq!(rig.slice("sound.eq")["preset"], "bassBoost");
    assert_eq!(rig.slice("sound.effects")["enabled"], false);
    assert_eq!(rig.slice("sound.track")["saved"], false);

    rig.player.play_index(0);
    settle("the track sound comes back", || rig.rate() == 0.8).await;
    assert_eq!(rig.slice("sound.eq")["preset"], "vocal");
    assert_eq!(rig.slice("sound.effects")["active"], "bass");
    assert_eq!(rig.slice("sound.track")["saved"], true);
}

#[tokio::test]
async fn forgetting_the_playing_track_restores_the_baseline() {
    let (_dir, rig) = rig(true).await;
    rig.play(&[1, 2]);
    rig.on_track(1).await;
    rig.call("sound.remember", json!(null)).await;
    rig.player.set_rate(1.5);
    rig.call("sound.set_eq_enabled", json!({ "on": true }))
        .await;
    rig.heard(1.5).await;
    assert!(!rig.settings.get().eq_enabled);

    rig.call("sound.forget", json!(null)).await;
    assert_eq!(rig.rate(), 1.0);
    assert_eq!(rig.slice("sound.eq")["enabled"], false);
    assert_eq!(rig.slice("sound.track")["saved"], false);
}

#[tokio::test]
async fn consecutive_remembered_tracks_keep_the_first_baseline() {
    let (_dir, rig) = rig(true).await;
    rig.play(&[1, 2, 3]);
    rig.on_track(1).await;
    rig.call("sound.remember", json!(null)).await;
    rig.player.set_rate(0.7);
    rig.heard(0.7).await;

    rig.player.next();
    rig.on_track(2).await;
    rig.call("sound.remember", json!(null)).await;
    rig.player.set_rate(1.6);
    rig.heard(1.6).await;

    rig.player.play_index(0);
    settle("track 1 sound", || rig.rate() == 0.7).await;
    rig.player.next();
    settle("track 2 sound", || rig.rate() == 1.6).await;
    rig.player.next();
    settle("the first baseline", || rig.rate() == 1.0).await;
}

#[tokio::test]
async fn remembering_needs_a_track() {
    let (_dir, rig) = rig(true).await;
    assert_eq!(rig.fail("sound.remember", json!(null)).await, "bad_args");
}

#[tokio::test]
async fn overrides_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    {
        let rig = open(dir.path(), true).await;
        rig.play(&[1, 2]);
        rig.on_track(1).await;
        rig.call("sound.remember", json!(null)).await;
        rig.player.set_rate(1.3);
        rig.call("sound.set_eq_band", json!({ "band": 0, "gain": 5 }))
            .await;
        rig.heard(1.3).await;
        rig.sound.flush().await.unwrap();
        rig.player.flush().await.unwrap();
        rig.settings.flush().await.unwrap();
    }
    let rig = open(dir.path(), true).await;
    assert_eq!(rig.player.now().track, Some(urn(1)));
    assert_eq!(rig.slice("sound.track")["saved"], true);
    assert_eq!(rig.slice("sound.eq")["gains"][0], 5.0);
    assert_eq!(rig.settings.get().eq_gains[0], 0.0);
    rig.player.next();
    settle("the baseline", || rig.rate() == 1.0).await;
    assert_eq!(rig.slice("sound.eq")["gains"][0], 0.0);
}

#[tokio::test]
async fn transport_updates_during_track_switch_do_not_clobber_saved_speed() {
    let (_dir, rig) = rig(true).await;
    rig.play(&[1, 2]);
    rig.on_track(1).await;
    rig.call("sound.remember", json!(null)).await;
    rig.player.set_rate(1.4);
    rig.heard(1.4).await;

    rig.player.next();
    settle("baseline on track 2", || rig.rate() == 1.0).await;

    rig.player.play_index(0);
    rig.player.set_transport(None, None);
    settle("saved rate restored on track 1", || rig.rate() == 1.4).await;
    rig.player.set_transport(None, None);
    assert_eq!(rig.rate(), 1.4);
}
