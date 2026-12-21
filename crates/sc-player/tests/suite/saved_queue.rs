use crate::common;

use common::{Script, current, ids, rig, slice, track, tracks};
use sc_player::{Player, RepeatMode};
use serde_json::{Value, json};

fn looped() -> Value {
    json!({ "a": 10.0, "b": 20.0 })
}

fn shuffled_player(player: &Player) -> Vec<i64> {
    player.play(track(3), Some(tracks(1..=12)), None);
    player.set_shuffle(true);
    player.set_repeat(RepeatMode::One);
    player.ab_cycle(10.0);
    player.ab_cycle(20.0);
    ids(&player.tracks())
}

#[tokio::test]
async fn a_peek_changes_nothing() {
    let rig = rig(Script::default()).await;
    shuffled_player(&rig.player);
    let now = slice(&rig.app, "player.now");
    let queue = slice(&rig.app, "player.queue");
    let order = ids(&rig.player.tracks());
    let _first = rig.player.peek_saved_queue();
    let _second = rig.player.peek_saved_queue();
    assert_eq!(slice(&rig.app, "player.now"), now);
    assert_eq!(slice(&rig.app, "player.queue"), queue);
    assert_eq!(ids(&rig.player.tracks()), order);
    assert_eq!(now["ab_loop"], looped());
    let _taken = rig.player.take_saved_queue();
    assert!(slice(&rig.app, "player.now")["ab_loop"].is_null());
}

#[tokio::test]
async fn a_restore_brings_back_the_queue_in_both_orders_and_the_loop() {
    let rig = rig(Script::default()).await;
    let order = shuffled_player(&rig.player);
    let kept = rig.player.peek_saved_queue();
    let again = rig.player.peek_saved_queue();
    rig.player.play(track(20), Some(tracks(20..=22)), None);
    rig.player.set_shuffle(false);
    rig.player.set_repeat(RepeatMode::Off);
    rig.player.ab_clear();
    assert_eq!(current(&rig.player), Some(20));

    rig.player.restore_queue(kept, true);
    let now = slice(&rig.app, "player.now");
    let queue = slice(&rig.app, "player.queue");
    assert_eq!(current(&rig.player), Some(3));
    assert_eq!(now["playing"], true);
    assert_eq!(now["ab_loop"], looped());
    assert_eq!(queue["shuffle"], true);
    assert_eq!(queue["repeat"], "one");
    assert_eq!(ids(&rig.player.tracks()), order);
    rig.player.set_shuffle(false);
    assert_eq!(ids(&rig.player.tracks()), (1..=12).collect::<Vec<_>>());

    rig.player.restore_queue(again, false);
    let now = slice(&rig.app, "player.now");
    assert_eq!(current(&rig.player), Some(3));
    assert_eq!(now["playing"], false);
    assert_eq!(now["ab_loop"], looped());
    assert_eq!(ids(&rig.player.tracks()), order);
    assert_eq!(slice(&rig.app, "player.queue")["shuffle"], true);
}

#[tokio::test]
async fn the_room_restore_still_pauses() {
    let rig = rig(Script::default()).await;
    shuffled_player(&rig.player);
    let saved = rig.player.take_saved_queue();
    rig.player.play(track(20), Some(tracks(20..=22)), None);
    rig.player.restore_saved_queue(saved);
    assert_eq!(current(&rig.player), Some(3));
    assert_eq!(slice(&rig.app, "player.now")["playing"], false);
}

#[tokio::test]
async fn a_restore_after_one_queue_edit_publishes_the_old_queue_at_once() {
    let rig = rig(Script::default()).await;
    rig.player.play(track(1), Some(tracks(1..=3)), None);
    let before = slice(&rig.app, "player.queue")["tracks"].clone();
    let saved = rig.player.peek_saved_queue();
    rig.player.add_next(vec![track(11), track(12)]);
    assert_eq!(ids(&rig.player.tracks()), [1, 11, 12, 2, 3]);
    assert_ne!(slice(&rig.app, "player.queue")["tracks"], before);
    rig.player.restore_queue(saved, true);
    assert_eq!(current(&rig.player), Some(1));
    assert_eq!(ids(&rig.player.tracks()), [1, 2, 3]);
    assert_eq!(slice(&rig.app, "player.queue")["tracks"], before);
}
