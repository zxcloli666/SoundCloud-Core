use std::time::Duration;

use crate::common::{Script, current, ids, page, rig, settle, track, tracks};
use sc_player::{QueueContext, QueueContextKind};

#[tokio::test]
async fn shuffled_playlist_includes_later_pages_before_the_first_page_runs_out() {
    let path = "/playlists/42/tracks";
    let script = Script::default().on(path, [page(1..=200, true), page(201..=300, false)]);
    let rig = rig(script).await;
    rig.player.set_shuffle(true);
    rig.player.play(
        track(5),
        Some(tracks(1..=200)),
        Some(QueueContext {
            kind: QueueContextKind::Playlist,
            id: Some("42".into()),
        }),
    );
    settle("whole playlist", || rig.player.tracks().len() == 300).await;
    let mut order = ids(&rig.player.tracks());
    assert_eq!(order[0], 5);
    assert!(order[1..200].iter().any(|&id| id > 200));
    order.sort_unstable();
    assert_eq!(order, (1..=300).collect::<Vec<_>>());
    assert_eq!(rig.hits(path), 2);
}

#[tokio::test]
async fn skipping_the_last_visible_track_during_shuffle_waits_for_the_playlist() {
    let path = "/playlists/42/tracks";
    let delayed = page(1..=6, false).after(Duration::from_millis(100));
    let rig = rig(Script::default().on(path, [delayed])).await;
    rig.player.set_shuffle(true);
    rig.player.play(
        track(1),
        Some(tracks([1])),
        Some(QueueContext {
            kind: QueueContextKind::Playlist,
            id: Some("42".into()),
        }),
    );
    settle("playlist started", || rig.hits(path) == 1).await;
    rig.player.next();
    settle("playlist continued", || {
        matches!(current(&rig.player), Some(2..=6))
    })
    .await;
    assert_eq!(rig.hits(path), 1);
}

#[tokio::test]
async fn clearing_a_pending_playlist_does_not_skip_to_a_manually_queued_track() {
    let path = "/playlists/42/tracks";
    let delayed = page([1, 2, 3], false).after(Duration::from_millis(150));
    let rig = rig(Script::default().on(path, [delayed])).await;
    rig.player.play(
        track(1),
        Some(tracks([1])),
        Some(QueueContext {
            kind: QueueContextKind::Playlist,
            id: Some("42".into()),
        }),
    );
    rig.player.next();
    settle("playlist requested", || rig.hits(path) == 1).await;
    rig.player.set_context(None);
    rig.player.add(tracks([9]), None);
    crate::common::quiet(250).await;
    assert_eq!(current(&rig.player), Some(1));
    assert_eq!(ids(&rig.player.tracks()), vec![1, 9]);
}

#[tokio::test]
async fn late_wave_response_does_not_pollute_a_replaced_queue() {
    let rig = rig(Script::default()).await;
    rig.player.set_queue(tracks(1..=3));
    let old = rig.player.queue_revision();
    rig.player.set_queue(tracks(4..=6));
    assert!(!rig.player.append_wave_if_current(old, tracks(7..=8)));
    assert_eq!(ids(&rig.player.tracks()), vec![4, 5, 6]);
    let current = rig.player.queue_revision();
    assert!(rig.player.append_wave_if_current(current, tracks(7..=8)));
    assert_eq!(ids(&rig.player.tracks()), vec![4, 5, 6, 7, 8]);
}

#[tokio::test]
async fn moving_a_wave_track_and_its_group_is_atomic_and_sticky() {
    use crate::common::urn;
    use serde_json::json;
    let rig = rig(Script::default()).await;
    rig.player.play(
        track(1),
        Some(tracks(1..=6)),
        Some(QueueContext {
            kind: QueueContextKind::Wave,
            id: None,
        }),
    );
    let args = json!({"from":4,"to":1,"moved":{"urn":urn(5),"origin":"added"}});
    rig.app
        .dispatch("player.queue_move", args.clone())
        .await
        .unwrap();
    let moved = rig.player.queue();
    assert_eq!(moved.tracks[1], urn(5));
    assert_eq!(
        moved.origins.get(&urn(5)),
        Some(&sc_player::QueueOrigin::Added)
    );
    assert!(rig.app.dispatch("player.queue_move", args).await.is_err());
    assert_eq!(rig.player.queue(), moved);
    rig.app
        .dispatch(
            "player.queue_move",
            json!({"from":1,"to":2,"moved":{"urn":urn(5),"origin":null}}),
        )
        .await
        .unwrap();
    assert_eq!(ids(&rig.player.tracks()), [1, 2, 5, 3, 4, 6]);
    assert!(rig.player.queue().origins.is_empty());
    rig.app
        .dispatch("player.queue_move", json!({"from":2,"to":4}))
        .await
        .unwrap();
    assert_eq!(ids(&rig.player.tracks()), [1, 2, 3, 4, 5, 6]);
}

#[tokio::test]
async fn library_similar_queue_does_not_start_a_second_wave_from_the_first_result() {
    let rig = rig(Script::default()).await;
    rig.player.play(
        track(1),
        Some(tracks(1..=3)),
        Some(QueueContext {
            kind: QueueContextKind::Similar,
            id: Some(crate::common::urn(90)),
        }),
    );
    crate::common::quiet(100).await;
    assert_eq!(rig.hits(&crate::common::wave_path(1)), 0);
}

#[tokio::test]
async fn delayed_drag_cannot_move_a_track_into_history() {
    let rig = rig(Script::default()).await;
    rig.player.play(track(1), Some(tracks(1..=6)), None);
    let args =
        serde_json::json!({"from":4,"to":1,"moved":{"urn":crate::common::urn(5),"origin":"added"}});
    rig.player.advance();
    let before = rig.player.queue();
    assert_eq!(current(&rig.player), Some(2));
    assert!(rig.app.dispatch("player.queue_move", args).await.is_err());
    assert_eq!(rig.player.queue(), before);
}

#[tokio::test]
async fn clearing_a_wave_ends_without_waiting_for_a_refill() {
    let rig = rig(Script::default()).await;
    rig.player.play(
        track(1),
        Some(tracks(1..=6)),
        Some(QueueContext {
            kind: QueueContextKind::Wave,
            id: None,
        }),
    );
    assert_eq!(rig.player.clear(), 6);
    let mut events = rig.player.subscribe();
    rig.player.advance();
    crate::common::expect(&mut events, "cleared wave", |event| {
        *event == sc_player::PlayerEvent::Ended(sc_player::EndReason::NoContinuation)
    })
    .await;
    assert!(!rig.player.now().playing);
}

#[tokio::test]
async fn play_shelf_publishes_wave_context_atomically() {
    let rig = rig(Script::default()).await;
    let mut bus = rig.app.store().bus().subscribe();
    rig.player.play_shelf(
        track(1),
        tracks(1..=3),
        Some(QueueContext {
            kind: QueueContextKind::Wave,
            id: None,
        }),
    );
    let mut saw_queue = false;
    while let Ok(change) = bus.try_recv() {
        if let sc_app::Change::Slice(slice) = change
            && &*slice.key == sc_player::QUEUE_KEY
        {
            saw_queue = true;
            assert_eq!(slice.value["context"]["kind"], "wave");
        }
    }
    assert!(saw_queue);
}
