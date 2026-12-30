use crate::common::{Script, loaded, ok, open, rig, settle, track_json, urn};
use sc_api::testing::{Gate, Reply};
use sc_library::ListKey;
use sc_player::{TasteKind, TasteNote};
use serde_json::json;

fn first() -> Reply {
    let tracks: Vec<_> = (1..=5).map(track_json).collect();
    ok(&json!({"clusters":[{"id":"wave","tracks":tracks,"cursor":"a"}]}).to_string())
}

fn page(ids: impl IntoIterator<Item = i64>, cursor: &str) -> Reply {
    let tracks: Vec<_> = ids
        .into_iter()
        .map(|id| json!({"urn":urn(id),"track":track_json(id)}))
        .collect();
    ok(&json!({"tracks":tracks,"cursor":cursor}).to_string())
}

#[tokio::test]
async fn wave_advances_past_a_duplicate_page_and_keeps_a_manual_head() {
    let gate = Gate::closed();
    let script = Script::default()
        .on("/recommendations", [first()])
        .on(
            "/recommendations/wave",
            [
                page(1..=5, "b").until(&gate),
                page(6..=12, "c"),
                page(13..=19, "d"),
            ],
        )
        .on("POST /recommendations/wave/feedback", [ok("{}")]);
    let rig = rig(script).await;
    rig.sign_in().await;
    open(&rig, json!({"list":"home_wave"})).await;
    loaded(&rig, "home_wave", 5).await;
    assert!(rig.library.play(&ListKey::HomeWave, None, false).await);
    settle("blocked refill", || {
        rig.server.count("/recommendations/wave") > 0
    })
    .await;
    rig.player
        .add_next(vec![serde_json::from_value(track_json(90)).unwrap()]);
    gate.open();
    settle("refill after edit", || rig.player.tracks().len() > 6).await;
    let ids: Vec<_> = rig.player.tracks().iter().map(|t| t.id).collect();
    assert_eq!(ids[..6], [1, 90, 2, 3, 4, 5]);
    assert_eq!(
        ids.iter().collect::<std::collections::HashSet<_>>().len(),
        ids.len()
    );
    assert!(
        rig.server
            .hits()
            .iter()
            .any(|h| h.path.contains("cursor=b"))
    );
}

#[tokio::test]
async fn wave_stale_feedback_cannot_win_with_an_identical_cursor() {
    let gate = Gate::closed();
    let script = Script::default()
        .on("/recommendations", [first()])
        .on(
            "/recommendations/wave",
            [page(51..=59, "a").until(&gate), page(11..=19, "a")],
        )
        .on("POST /recommendations/wave/feedback", [ok("{}")]);
    let rig = rig(script).await;
    rig.sign_in().await;
    open(&rig, json!({"list":"home_wave"})).await;
    loaded(&rig, "home_wave", 5).await;
    assert!(rig.library.play(&ListKey::HomeWave, None, false).await);
    settle("pending", || rig.server.count("/recommendations/wave") == 1).await;
    rig.player.note_taste(TasteNote {
        kind: TasteKind::Like,
        urn: urn(1),
        share: None,
    });
    settle("new generation", || {
        rig.player.tracks().iter().any(|t| t.id == 11)
    })
    .await;
    gate.open();
    tokio::task::yield_now().await;
    assert!(!rig.player.tracks().iter().any(|t| t.id >= 51));
}

#[tokio::test]
async fn full_play_and_skip_do_not_abort_in_flight_wave_refill() {
    let gate = Gate::closed();
    let script = Script::default()
        .on("/recommendations", [first()])
        .on(
            "/recommendations/wave",
            [page(11..=18, "b").until(&gate), page(51..=58, "c")],
        )
        .on("POST /recommendations/wave/feedback", [ok("{}")]);
    let rig = rig(script).await;
    rig.sign_in().await;
    open(&rig, json!({"list":"home_wave"})).await;
    loaded(&rig, "home_wave", 5).await;
    assert!(rig.library.play(&ListKey::HomeWave, None, false).await);
    settle("refill in flight", || {
        rig.server.count("/recommendations/wave") == 1
    })
    .await;
    rig.player.note_taste(TasteNote {
        kind: TasteKind::FullPlay,
        urn: urn(1),
        share: Some(1.0),
    });
    rig.player.note_taste(TasteNote {
        kind: TasteKind::Skip,
        urn: urn(2),
        share: Some(0.2),
    });
    crate::common::quiet(60).await;
    assert_eq!(rig.server.count("/recommendations/wave"), 1);
    gate.open();
    settle("in-flight refill landed", || {
        rig.player.tracks().iter().any(|t| t.id == 11)
    })
    .await;
    assert_eq!(rig.server.count("/recommendations/wave"), 1);
}

#[tokio::test]
async fn wave_empty_clusters_use_personal_page_without_crossing_shelves() {
    let rig = rig(Script::default()
        .on("/recommendations", [ok(r#"{"clusters":[]}"#)])
        .on("/recommendations/wave", [page(20..=25, "b")]))
    .await;
    rig.sign_in().await;
    open(&rig, json!({"list":"home_wave"})).await;
    loaded(&rig, "home_wave", 6).await;
    assert!(rig.library.play(&ListKey::HomeWave, None, false).await);
    assert_eq!(
        rig.player.queue().tracks,
        (20..=25).map(urn).collect::<Vec<_>>()
    );
    assert_eq!(rig.server.count("/recommendations/wave"), 1);
}

#[tokio::test]
async fn wave_same_cursor_empty_pages_do_not_spin() {
    let rig = rig(Script::default()
        .on("/recommendations", [first()])
        .on("POST /recommendations/wave/feedback", [ok("{}")])
        .on("/recommendations/wave", [page(1..=5, "a")]))
    .await;
    rig.sign_in().await;
    open(&rig, json!({"list":"home_wave"})).await;
    loaded(&rig, "home_wave", 5).await;
    assert!(rig.library.play(&ListKey::HomeWave, None, false).await);
    settle("repeated page", || {
        rig.server.count("/recommendations/wave") > 0
    })
    .await;
    crate::common::quiet(100).await;
    assert_eq!(
        rig.player.queue().tracks,
        (1..=5).map(urn).collect::<Vec<_>>()
    );
    assert_eq!(rig.server.count("/recommendations/wave"), 1);
}

#[tokio::test]
async fn wave_at_last_track_wakes_library_without_stalling() {
    let tracks: Vec<_> = (1..=5).map(track_json).collect();
    let first = json!({"clusters":[{"id":"wave","tracks":tracks,"cursor":"a"}]});
    let rig = rig(Script::default()
        .on("/recommendations", [ok(&first.to_string())])
        .on("POST /recommendations/wave/feedback", [ok("{}"), ok("{}")])
        .on(
            "/recommendations/wave",
            [Reply::json(500, "{}"), page(10..=15, "b")],
        ))
    .await;
    rig.sign_in().await;
    open(&rig, json!({"list":"home_wave"})).await;
    loaded(&rig, "home_wave", 5).await;
    assert!(
        rig.library
            .play(&ListKey::HomeWave, Some(&urn(5)), false)
            .await
    );
    settle("initial refill failed", || {
        rig.server.count("/recommendations/wave") >= 1
    })
    .await;
    crate::common::quiet(80).await;
    rig.player.advance();
    settle("woke library at remaining zero", || {
        rig.player.current().is_some_and(|t| t.id == 10)
    })
    .await;
}

#[tokio::test]
async fn moving_a_manual_track_to_the_wave_tail_keeps_refill_active() {
    let tracks: Vec<_> = (1..=8).map(track_json).collect();
    let first = json!({"clusters":[{"id":"wave","tracks":tracks,"cursor":"a"}]});
    let rig = rig(Script::default()
        .on("/recommendations", [ok(&first.to_string())])
        .on("/recommendations/wave", [page(10..=18, "b")])
        .on("POST /recommendations/wave/feedback", [ok("{}")]))
    .await;
    rig.sign_in().await;
    open(&rig, json!({"list":"home_wave"})).await;
    loaded(&rig, "home_wave", 8).await;
    assert!(rig.library.play(&ListKey::HomeWave, None, false).await);
    rig.player
        .add_next(vec![serde_json::from_value(track_json(90)).unwrap()]);
    rig.call(
        "player.queue_move",
        json!({"from":1,"to":8,"moved":{"urn":urn(90),"origin":null}}),
    )
    .await;
    rig.player.play_index(8);
    settle("manual tail refill", || rig.player.tracks().len() > 9).await;
    assert_eq!(rig.player.now().track, Some(urn(90)));
}

#[tokio::test]
async fn freshly_hidden_tail_does_not_block_wave_refill() {
    let tracks: Vec<_> = (1..=8).map(track_json).collect();
    let first = json!({"clusters":[{"id":"wave","tracks":tracks,"cursor":"a"}]});
    let rig = rig(Script::default()
        .on("/recommendations", [ok(&first.to_string())])
        .on("/recommendations/wave", [page(10..=18, "b")])
        .on("POST /recommendations/wave/feedback", [ok("{}"), ok("{}")]))
    .await;
    rig.sign_in().await;
    open(&rig, json!({"list":"home_wave"})).await;
    loaded(&rig, "home_wave", 8).await;
    assert!(rig.library.play(&ListKey::HomeWave, None, false).await);
    settle("initial feedback", || {
        rig.server.count("/recommendations/wave/feedback") == 1
    })
    .await;
    rig.player.set_hidden(Some(std::sync::Arc::new(|track| {
        (2..=8).contains(&track.id)
    })));
    rig.player.advance();
    settle("continued wave", || {
        rig.player.current().is_some_and(|track| track.id >= 10)
    })
    .await;
    assert_eq!(rig.server.count("/recommendations/wave"), 1);
}
