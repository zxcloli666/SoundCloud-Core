use super::*;
use sc_api::testing::{Gate, Reply};
use serde_json::json;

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

#[tokio::test]
async fn the_last_top_up_page_plays_even_with_autoplay_disabled() {
    let slow = page([3, 4], false).after(Duration::from_millis(150));
    let script = Script::default().on(LIKES, [slow]);
    let rig = rig_with(
        script,
        Timing {
            top_up_delay: Duration::from_millis(10),
            ..timing()
        },
    )
    .await;
    rig.settings(serde_json::json!({"autoplay": false})).await;
    rig.player.play(
        track(2),
        Some(tracks(1..=2)),
        context(QueueContextKind::Likes),
    );
    settle("top up started", || rig.hits(LIKES) == 1).await;
    rig.player.advance();
    settle("last page", || current(&rig.player) == Some(3)).await;
    assert_eq!(ids(&rig.player.tracks()), vec![1, 2, 3, 4]);
    assert_eq!(rig.hits(LIKES), 1);
}

#[tokio::test]
async fn similar_stops_on_a_repeated_cursor_without_new_tracks() {
    let repeat = || {
        sc_api::testing::Reply::json(
            200,
            &serde_json::json!({
                "tracks":[{"id":1,"urn":urn(1),"track":common::track_json(1)}],"cursor":"same"
            })
            .to_string(),
        )
    };
    let script = Script::default().on(&wave_path(1), [repeat(), repeat(), wave([9])]);
    let rig = rig(script).await;
    rig.settings(serde_json::json!({"autoplay":false})).await;
    rig.player.play(track(1), None, None);
    rig.player.set_context(context(QueueContextKind::Similar));
    settle("first page", || rig.hits(&wave_path(1)) == 1).await;
    let mut events = rig.player.subscribe();
    rig.player.advance();
    expect(&mut events, "exhausted", |e| {
        *e == PlayerEvent::Ended(EndReason::AutoplayOff)
    })
    .await;
    assert_eq!(rig.hits(&wave_path(1)), 2);
    assert_eq!(ids(&rig.player.tracks()), [1]);
}

#[tokio::test]
async fn stale_top_ups_do_not_drain_a_replaced_shelf() {
    let gate = Gate::closed();
    let script = Script::default().on(LIKES, [page(4..=9, true).until(&gate), page([10], false)]);
    let rig = rig_with(
        script,
        Timing {
            top_up_delay: Duration::from_millis(5),
            ..timing()
        },
    )
    .await;
    rig.settings(json!({"autoplay":false})).await;
    rig.player.play(
        track(1),
        Some(tracks(1..=3)),
        context(QueueContextKind::Likes),
    );
    settle("first page pending", || rig.hits(LIKES) == 1).await;
    rig.player.play_index(1);
    common::quiet(50).await;
    rig.player.play_index(2);
    common::quiet(50).await;
    rig.player.play(track(90), Some(tracks(90..=94)), None);
    gate.open();
    common::quiet(150).await;
    assert_eq!(rig.hits(LIKES), 1);
    assert_eq!(ids(&rig.player.tracks()), [90, 91, 92, 93, 94]);
}

#[tokio::test]
async fn a_cyclic_superlikes_link_is_not_requested_twice() {
    let reply = |link| {
        Reply::json(
            200,
            &json!({"collection":[common::track_json(1)],"next_href":link}).to_string(),
        )
    };
    let script = Script::default().on(
        "/superlikes",
        [
            reply("?limit=50&offset=2"),
            reply("?limit=50&offset=1"),
            page([9], false),
        ],
    );
    let rig = rig(script).await;
    rig.settings(json!({"autoplay":false})).await;
    rig.player.play(
        track(1),
        Some(tracks([1])),
        context(QueueContextKind::Superlikes),
    );
    let mut events = rig.player.subscribe();
    rig.player.advance();
    expect(&mut events, "exhausted", |e| {
        *e == PlayerEvent::Ended(EndReason::AutoplayOff)
    })
    .await;
    assert_eq!(rig.hits("/superlikes"), 2);
}

#[tokio::test]
async fn repeated_likes_page_ends_without_requesting_another_copy() {
    let script = Script::default().on(LIKES, [page([1], true), page([1], true), page([9], false)]);
    let rig = rig(script).await;
    rig.settings(json!({"autoplay":false})).await;
    rig.player.play(
        track(1),
        Some(tracks([1])),
        context(QueueContextKind::Likes),
    );
    let mut events = rig.player.subscribe();
    rig.player.advance();
    expect(&mut events, "exhausted", |e| {
        *e == PlayerEvent::Ended(EndReason::AutoplayOff)
    })
    .await;
    assert_eq!(rig.hits(LIKES), 2);
}

#[tokio::test]
async fn distinct_pages_already_in_the_queue_are_not_a_cycle() {
    let mut pages: Vec<_> = (1..=6).map(|id| page([id], true)).collect();
    pages.push(page([7], false));
    let rig = rig(Script::default().on(LIKES, pages)).await;
    rig.settings(json!({"autoplay":false})).await;
    rig.player.play(
        track(6),
        Some(tracks(1..=6)),
        context(QueueContextKind::Likes),
    );
    rig.player.advance();
    settle("previously unseen track", || {
        current(&rig.player) == Some(7)
    })
    .await;
    assert_eq!(rig.hits(LIKES), 7);
}
