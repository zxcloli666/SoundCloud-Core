use std::time::Duration;

use serde_json::json;

use crate::rig::{rig, shelf, track, until, urn};
use crate::server::Trickle;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stuck_load_is_skipped_after_the_set_time() {
    let mut stock = shelf(&[(1, 2.0), (2, 2.0)]);
    stock.stalled.insert(1);
    stock.stuck_after = Some(Duration::from_millis(400));
    let rig = rig(stock).await;
    rig.settings(json!({ "skip_stuck_after_sec": 10 })).await;
    let mut notices = rig.notices();
    rig.play(&[track(1, 2.0), track(2, 2.0)]);

    until("track 1 downloads", || rig.deck()["loading"] == true).await;
    let notice = notices.next().await;
    assert_eq!(notice["kind"], "skipped_stuck");
    assert_eq!(notice["urn"], urn(1));
    assert_eq!(notice["title"], "track 1");
    until("track 2 plays", || rig.playing_file(2)).await;
}

const FLOWING: Trickle = Trickle {
    chunk: 8 * 1024,
    every: Duration::from_millis(100),
    stop_after: None,
    announced: false,
};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_slow_load_that_keeps_receiving_bytes_is_not_skipped() {
    let mut stock = shelf(&[(1, 12.0), (2, 2.0)]);
    stock.trickled.insert(1, FLOWING);
    stock.stuck_after = Some(Duration::from_secs(5));
    let rig = rig(stock).await;
    rig.settings(json!({ "skip_stuck_after_sec": 10 })).await;
    let mut notices = rig.notices();
    rig.play(&[track(1, 12.0), track(2, 2.0)]);

    until("track 1 downloads", || rig.deck()["loading"] == true).await;
    until("track 1 plays", || rig.playing_file(1)).await;
    assert_eq!(rig.current(), Some(1));
    let skipped = tokio::time::timeout(Duration::from_millis(300), notices.next()).await;
    assert!(skipped.is_err() || skipped.unwrap()["kind"] != "skipped_stuck");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_load_whose_bytes_stop_coming_is_still_skipped() {
    let mut stock = shelf(&[(1, 6.0), (2, 2.0)]);
    stock.trickled.insert(
        1,
        Trickle {
            stop_after: Some(3),
            ..FLOWING
        },
    );
    stock.stuck_after = Some(Duration::from_millis(2500));
    let rig = rig(stock).await;
    rig.settings(json!({ "skip_stuck_after_sec": 10 })).await;
    let mut notices = rig.notices();
    rig.play(&[track(1, 6.0), track(2, 2.0)]);

    let notice = notices.next().await;
    assert_eq!(notice["kind"], "skipped_stuck");
    assert_eq!(notice["urn"], urn(1));
    until("track 2 plays", || rig.playing_file(2)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stuck_load_with_the_setting_off_keeps_waiting() {
    let mut stock = shelf(&[(1, 2.0), (2, 2.0)]);
    stock.stalled.insert(1);
    stock.stuck_after = Some(Duration::from_millis(400));
    let rig = rig(stock).await;
    rig.play(&[track(1, 2.0), track(2, 2.0)]);

    until("track 1 downloads", || rig.deck()["loading"] == true).await;
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert_eq!(rig.current(), Some(1));
    assert_eq!(rig.deck()["loading"], true);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_file_that_ends_early_is_fetched_again_once_then_called_damaged() {
    let rig = rig(shelf(&[(1, 1.0), (2, 2.0)])).await;
    let mut notices = rig.notices();
    let mut long = track(1, 1.0);
    long.duration = 60_000;
    rig.play(&[long, track(2, 2.0)]);

    until("track 1 plays", || rig.playing_file(1)).await;
    let notice = notices.next().await;
    assert_eq!(notice["kind"], "file_damaged");
    assert_eq!(rig.server.hits("GET", "/audio/1").len(), 2);
    until("track 2 plays", || rig.playing_file(2)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unplayable_track_is_reported_and_the_player_pauses() {
    let mut stock = shelf(&[(1, 2.0)]);
    stock.broken.insert(1);
    let rig = rig(stock).await;
    let mut notices = rig.notices();
    rig.play(&[track(1, 2.0)]);

    let notice = notices.next().await;
    assert_eq!(notice["kind"], "load_error");
    assert_eq!(notice["urn"], urn(1));
    assert!(notice["detail"].as_str().unwrap().contains("decode"));
    until("the player pauses", || !rig.player.now().playing).await;
    assert_eq!(rig.deck()["file"], serde_json::Value::Null);
    assert!(!rig.cache.is_cached(&urn(1)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_halted_skip_streak_says_the_servers_are_down_when_the_status_page_does() {
    let ids = [1, 2, 3, 4];
    let mut stock = shelf(&ids.map(|id| (id, 2.0)));
    stock.broken.extend(ids);
    stock.playback = Some("down");
    let rig = rig(stock).await;
    rig.settings(json!({ "skip_stuck_after_sec": 10 })).await;
    let mut notices = rig.notices();
    rig.play(&ids.map(|id| track(id, 2.0)));

    let mut seen = Vec::new();
    while !seen
        .last()
        .is_some_and(|seen: &String| seen.starts_with("servers_down"))
    {
        let notice = notices.next().await;
        let id = notice["urn"]
            .as_str()
            .unwrap()
            .trim_start_matches("soundcloud:tracks:");
        seen.push(format!("{} {id}", notice["kind"].as_str().unwrap()));
    }
    assert_eq!(
        seen,
        [
            "load_error 1",
            "load_error 2",
            "load_error 3",
            "load_error 4",
            "skip_halted 4",
            "servers_down 4"
        ]
    );
    assert!(!rig.player.now().playing);
    assert_eq!(rig.current(), Some(4));
}
