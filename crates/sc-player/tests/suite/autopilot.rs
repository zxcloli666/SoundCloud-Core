use crate::common;

use std::time::Duration;

use common::{
    Script, current, expect, ids, page, related_path, rig, rig_with, settle, status, timing, track,
    tracks, urn, wave, wave_path,
};
use sc_player::{EndReason, PlayerEvent, QueueContext, QueueContextKind, QueueOrigin, Timing};

const LIKES: &str = "/me/likes/tracks";

fn context(kind: QueueContextKind) -> Option<QueueContext> {
    Some(QueueContext { kind, id: None })
}

#[tokio::test]
async fn the_end_of_the_queue_continues_with_the_wave() {
    let script = Script::default().on(&wave_path(3), [wave([10, 2, 11, 11, 12])]);
    let rig = rig(script).await;
    rig.player.play(track(3), Some(tracks(1..=3)), None);
    rig.player.advance();
    settle("wave", || current(&rig.player) == Some(10)).await;
    assert_eq!(ids(&rig.player.tracks()), vec![1, 2, 3, 10, 11, 12]);
    let queue = rig.player.queue();
    assert_eq!(queue.origins.get(&urn(11)), Some(&QueueOrigin::Auto));
    assert!(rig.player.now().playing);
    assert_eq!(rig.hits(&wave_path(3)), 1);
    assert_eq!(rig.hits(&related_path(3)), 0);
    let asked = &rig.server.hits()[0].path;
    assert!(asked.contains("limit=20"), "{asked}");
    assert!(asked.contains("hide_listened=1"), "{asked}");
    assert!(asked.contains("hide_liked=0"), "{asked}");
}

#[tokio::test]
async fn the_wave_asks_with_the_soundwave_settings() {
    let script = Script::default().on(&wave_path(1), [wave([10])]);
    let rig = rig(script).await;
    rig.settings(serde_json::json!({
        "soundwave_languages": ["ru", "en"],
        "soundwave_genres": ["techno"],
        "soundwave_hide_listened": false,
        "soundwave_hide_liked": true,
    }))
    .await;
    rig.player.play(track(1), None, None);
    rig.player.advance();
    settle("wave", || current(&rig.player) == Some(10)).await;
    let asked = &rig.server.hits()[0].path;
    assert!(asked.contains("languages=en%2Cru"), "{asked}");
    assert!(asked.contains("genres=techno"), "{asked}");
    assert!(asked.contains("hide_listened=0"), "{asked}");
    assert!(asked.contains("hide_liked=1"), "{asked}");
}

#[tokio::test]
async fn locally_liked_tracks_are_filtered_from_the_wave_when_hide_liked_is_on() {
    let script = Script::default().on(&wave_path(1), [wave([10, 11])]);
    let rig = rig(script).await;
    rig.player
        .set_liked(std::collections::HashSet::from([urn(10)]));
    rig.settings(serde_json::json!({
        "soundwave_hide_liked": true,
    }))
    .await;
    rig.player.play(track(1), None, None);
    rig.player.advance();
    settle("wave", || current(&rig.player) == Some(11)).await;
    assert_eq!(ids(&rig.player.tracks()), vec![1, 11]);
}

#[tokio::test]
async fn an_empty_wave_falls_back_to_related() {
    let script = Script::default()
        .on(&wave_path(1), [wave([])])
        .on(&related_path(1), [page([20, 21], false)]);
    let rig = rig(script).await;
    rig.player.play(track(1), None, None);
    rig.player.advance();
    settle("related", || current(&rig.player) == Some(20)).await;
    assert_eq!(ids(&rig.player.tracks()), vec![1, 20, 21]);
    assert_eq!(rig.hits(&related_path(1)), 1);
}

#[tokio::test]
async fn nothing_to_continue_with_ends_the_queue() {
    let script = Script::default()
        .on(&wave_path(1), [wave([1])])
        .on(&related_path(1), [status(404)]);
    let rig = rig(script).await;
    rig.player.play(track(1), None, None);
    let mut events = rig.player.subscribe();
    rig.player.advance();
    expect(&mut events, "no continuation", |event| {
        *event == PlayerEvent::Ended(EndReason::NoContinuation)
    })
    .await;
    assert!(!rig.player.now().playing);
    assert_eq!(current(&rig.player), Some(1));
}

#[tokio::test]
async fn hidden_tracks_never_come_from_the_wave() {
    let script = Script::default().on(&wave_path(1), [wave([10, 11])]);
    let rig = rig(script).await;
    rig.player
        .set_hidden(Some(std::sync::Arc::new(|track: &sc_model::Track| {
            track.id == 10
        })));
    rig.player.play(track(1), None, None);
    rig.player.advance();
    settle("wave", || current(&rig.player) == Some(11)).await;
    assert_eq!(ids(&rig.player.tracks()), vec![1, 11]);
}

#[tokio::test]
async fn the_context_plays_before_the_wave() {
    let script = Script::default()
        .on(LIKES, [page([1, 2, 3, 4], false)])
        .on(&wave_path(4), [wave([30])]);
    let rig = rig(script).await;
    rig.player.play(
        track(1),
        Some(tracks(1..=2)),
        context(QueueContextKind::Likes),
    );
    rig.player.advance();
    rig.player.advance();
    settle("likes", || current(&rig.player) == Some(3)).await;
    assert_eq!(rig.hits(&wave_path(2)), 0);
    rig.player.advance();
    assert_eq!(current(&rig.player), Some(4));
    rig.player.advance();
    settle("wave after likes", || current(&rig.player) == Some(30)).await;
    assert_eq!(ids(&rig.player.tracks()), vec![1, 2, 3, 4, 30]);
    assert_eq!(rig.hits(LIKES), 1);
    let queue = rig.player.queue();
    assert_eq!(queue.origins.get(&urn(3)), None);
    assert_eq!(queue.origins.get(&urn(30)), Some(&QueueOrigin::Auto));
}

#[tokio::test]
async fn a_failing_context_is_retried_then_left_for_the_wave() {
    let script = Script::default()
        .on(LIKES, [status(400)])
        .on(&wave_path(2), [wave([60])]);
    let rig = rig(script).await;
    rig.player.play(
        track(2),
        Some(tracks(1..=2)),
        context(QueueContextKind::Likes),
    );
    rig.player.advance();
    settle("wave", || current(&rig.player) == Some(60)).await;
    assert_eq!(rig.hits(LIKES), 3);
}

#[tokio::test]
async fn one_autopilot_runs_at_a_time() {
    let slow = wave([10, 11]).after(Duration::from_millis(150));
    let script = Script::default().on(&wave_path(1), [slow]);
    let rig = rig(script).await;
    rig.player.play(track(1), None, None);
    rig.player.advance();
    rig.player.next();
    rig.player.advance();
    settle("wave", || current(&rig.player) == Some(10)).await;
    assert_eq!(rig.hits(&wave_path(1)), 1);
    assert_eq!(ids(&rig.player.tracks()), vec![1, 10, 11]);
}

#[tokio::test]
async fn a_new_track_drops_a_running_autopilot() {
    let slow = wave([10, 11]).after(Duration::from_millis(150));
    let script = Script::default().on(&wave_path(1), [slow]);
    let rig = rig(script).await;
    rig.player.play(track(1), None, None);
    rig.player.advance();
    settle("wave asked", || rig.hits(&wave_path(1)) == 1).await;
    rig.player.play(track(50), Some(tracks([50, 51])), None);
    common::quiet(250).await;
    assert_eq!(current(&rig.player), Some(50));
    assert_eq!(ids(&rig.player.tracks()), vec![50, 51]);
}

#[tokio::test]
async fn the_queue_is_topped_up_before_it_runs_dry() {
    let script = Script::default().on(&wave_path(1), [wave([10, 11, 12])]);
    let timing = Timing {
        top_up_delay: Duration::from_millis(20),
        ..timing()
    };
    let rig = rig_with(script, timing).await;
    rig.player.play(track(1), Some(tracks(1..=2)), None);
    settle("top-up", || rig.player.tracks().len() == 5).await;
    assert_eq!(current(&rig.player), Some(1));
    assert_eq!(ids(&rig.player.tracks()), vec![1, 2, 10, 11, 12]);
    assert_eq!(
        rig.player.queue().origins.get(&urn(12)),
        Some(&QueueOrigin::Auto)
    );
    common::quiet(100).await;
    assert_eq!(rig.hits(&wave_path(1)), 1);
}

#[tokio::test]
async fn similar_starts_from_the_playing_track() {
    let script = Script::default().on(&wave_path(1), [wave([40, 1, 41])]);
    let rig = rig(script).await;
    rig.player.set_context(context(QueueContextKind::Similar));
    assert_eq!(rig.player.queue().context, None);
    rig.player.play(track(1), None, None);
    rig.player.set_context(context(QueueContextKind::Similar));
    settle("similar", || rig.player.tracks().len() == 3).await;
    assert_eq!(ids(&rig.player.tracks()), vec![1, 40, 41]);
    assert_eq!(
        rig.player.queue().context.map(|context| context.kind),
        Some(QueueContextKind::Similar)
    );
}

#[tokio::test]
async fn shuffled_likes_are_loaded_whole_at_once() {
    let script = Script::default().on(LIKES, [page(1..=6, false)]);
    let rig = rig(script).await;
    rig.player.set_shuffle(true);
    rig.player.play(
        track(1),
        Some(tracks(1..=2)),
        context(QueueContextKind::Likes),
    );
    settle("all likes", || rig.player.tracks().len() == 6).await;
    let mut all = ids(&rig.player.tracks());
    all.sort();
    assert_eq!(all, (1..=6).collect::<Vec<_>>());
    assert_eq!(rig.hits(LIKES), 1);
    assert!(rig.server.hits()[0].path.contains("limit=200"));
}

#[tokio::test]
async fn a_context_page_of_skipped_tracks_pulls_the_next_one() {
    let script = Script::default().on(LIKES, [page([2, 3], true), page([4], false)]);
    let rig = rig(script).await;
    rig.player
        .set_disliked(std::collections::HashSet::from([urn(2), urn(3)]));
    rig.player.play(
        track(1),
        Some(tracks([1])),
        context(QueueContextKind::Likes),
    );
    rig.player.advance();
    settle("second page", || current(&rig.player) == Some(4)).await;
    assert_eq!(ids(&rig.player.tracks()), vec![1, 2, 3, 4]);
    assert_eq!(rig.hits(LIKES), 2);
}

#[tokio::test]
async fn the_top_up_and_the_autopilot_share_the_context_pages() {
    let slow = page([3, 4], true).after(Duration::from_millis(100));
    let script = Script::default().on(LIKES, [slow, page([5, 6], false)]);
    let timing = Timing {
        top_up_delay: Duration::from_millis(10),
        ..timing()
    };
    let rig = rig_with(script, timing).await;
    rig.player.play(
        track(2),
        Some(tracks(1..=2)),
        context(QueueContextKind::Likes),
    );
    rig.player.advance();
    settle("both pages", || rig.player.tracks().len() == 6).await;
    assert_eq!(ids(&rig.player.tracks()), vec![1, 2, 3, 4, 5, 6]);
    assert_eq!(current(&rig.player), Some(3));
    let pages: Vec<String> = rig
        .server
        .hits()
        .iter()
        .map(|hit| hit.path.clone())
        .collect();
    assert_eq!(pages.len(), 2);
    assert!(pages[0].contains("page=0"), "{pages:?}");
    assert!(pages[1].contains("page=1"), "{pages:?}");
}
