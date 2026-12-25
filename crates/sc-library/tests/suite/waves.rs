use crate::common;

use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::{
    Rig, Script, encoded, get, hit_body, loaded, ok, open, page, rig, rig_with, settle, status,
    timing, track_json, urn,
};
use sc_api::testing::{Gate, Reply};
use sc_app::Change;
use sc_library::Timing;
use serde_json::{Value, json};

fn hits(rig: &Rig, start: &str) -> usize {
    rig.server
        .hits()
        .iter()
        .filter(|hit| hit.path.starts_with(start))
        .count()
}

fn view(rig: &Rig, list: &str) -> Value {
    get(&rig.app, &format!("list:{list}")).unwrap_or(Value::Null)
}

fn related(id: i64) -> String {
    format!("/tracks/{}/related", encoded(&urn(id)))
}

#[tokio::test]
async fn the_home_wave_shows_clusters_and_steers_with_taste() {
    let wave: Vec<Value> = (1..=5).map(track_json).collect();
    let clusters = json!({ "clusters": [
        { "id": "wave", "track_ids": ["1", "2", "3", "4", "5"], "tracks": wave, "cursor": "w1" },
        { "id": "same_vibe", "track_ids": [6],
          "neighbors": [{ "artist_id": "a", "artist_name": "A", "track_id": "6" }] },
        { "id": "mystery", "track_ids": ["9"] },
    ]});
    let script = Script::default()
        .on("/recommendations", [ok(&clusters.to_string())])
        .on("/tracks", [page([6], false)])
        .on(
            "POST /recommendations/wave/feedback",
            [ok(r#"{"cursor":"w2"}"#)],
        );
    let rig = rig(script).await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "home_wave" })).await;
    loaded(&rig, "home_wave", 5).await;
    let page = &view(&rig, "home_wave")["page"];
    assert_eq!(page["clusters"][0]["id"], "wave");
    assert_eq!(page["clusters"][1]["id"], "same_vibe");
    assert_eq!(page["clusters"][1]["neighbors"][0]["track_urn"], urn(6));
    assert_eq!(page["clusters"].as_array().unwrap().len(), 2);
    assert!(
        rig.server
            .hits()
            .iter()
            .any(|hit| hit.path == "/recommendations?hide_listened=1&hide_liked=0")
    );
    rig.call("library.set_disliked", json!({ "urn": urn(3), "on": true }))
        .await;
    rig.call("library.play", json!({ "key": { "list": "home_wave" } }))
        .await;
    let server = &rig.server;
    settle("wave feedback", || {
        server.count("/recommendations/wave/feedback") > 0
    })
    .await;
    let sent = hit_body(&rig, "POST", "/recommendations/wave/feedback");
    assert_eq!(
        sent[0],
        json!({ "cursor": "w1", "negatives": 1, "positives": 0 })
    );
    let queue = get(&rig.app, "player.queue").unwrap();
    assert_eq!(queue["context"]["kind"], "wave");
    let start = json!({ "key": { "list": "home_wave" }, "cluster": "same_vibe", "start": urn(6) });
    assert_eq!(rig.call("library.play_cluster", start).await, true);
    settle("click feedback", || {
        server.count("/recommendations/feedback") > 0
    })
    .await;
    let click = hit_body(&rig, "POST", "/recommendations/feedback");
    assert_eq!(
        click[0],
        json!({ "clusterId": "same_vibe", "type": "click" })
    );
}

#[tokio::test]
async fn a_library_wave_waits_for_taste_writes_like_the_autopilot() {
    let batch =
        json!({ "tracks": [{ "id": 1, "urn": urn(1), "track": track_json(1) }], "cursor": "m1" });
    let gate = Gate::closed();
    let script = Script::default()
        .on("POST /events", [Reply::json(200, "{}").until(&gate)])
        .on("/recommendations/wave", [ok(&batch.to_string())]);
    let rig = rig(script).await;
    rig.sign_in().await;
    rig.call("library.like", json!({ "urn": urn(8), "on": true }))
        .await;
    let server = &rig.server;
    settle("taste write sent", || server.count("/events") == 1).await;
    open(&rig, json!({ "list": "moments" })).await;
    assert_eq!(view(&rig, "moments:")["fetching"], true);
    assert_eq!(hits(&rig, "/recommendations/wave"), 0);
    gate.open();
    loaded(&rig, "moments:", 1).await;
    let wave = rig
        .server
        .hits()
        .iter()
        .find(|hit| hit.path.starts_with("/recommendations/wave"))
        .map(|hit| hit.path.clone())
        .unwrap();
    assert!(
        wave.starts_with("/recommendations/wave?limit=8&mode=moments"),
        "{wave}"
    );
    assert_eq!(view(&rig, "moments:")["more"], true);
}

#[tokio::test]
async fn the_home_station_pick_persists_and_falls_back_to_the_wave() {
    let wave: Vec<Value> = (1..=5).map(track_json).collect();
    let clusters = json!({ "clusters": [
        { "id": "wave", "track_ids": ["1", "2", "3", "4", "5"], "tracks": wave, "cursor": "w1" },
        { "id": "same_vibe", "track_ids": ["6"], "tracks": [track_json(6)] },
    ]});
    let script = Script::default().on("/recommendations", [ok(&clusters.to_string())]);
    let rig = rig_with(script, timing(), |data| {
        std::fs::create_dir_all(data).unwrap();
        let old = r#"{"state":{"homeStation":"deep_cuts"},"version":0}"#;
        std::fs::write(data.join("sc-settings.json"), old).unwrap();
    })
    .await;
    let home = get(&rig.app, "library.home").unwrap();
    assert_eq!(
        home,
        json!({ "station": "deep_cuts", "active": "deep_cuts" })
    );
    rig.sign_in().await;
    open(&rig, json!({ "list": "home_wave" })).await;
    loaded(&rig, "home_wave", 5).await;
    let app = rig.app.clone();
    settle("wave fallback", move || {
        get(&app, "library.home").is_some_and(|home| home["active"] == "wave")
    })
    .await;
    rig.call("library.home_station", json!({ "station": "same_vibe" }))
        .await;
    let home = get(&rig.app, "library.home").unwrap();
    assert_eq!(
        home,
        json!({ "station": "same_vibe", "active": "same_vibe" })
    );
    let file = rig.dir.path().join("state").join("home.json");
    settle("home doc", || {
        std::fs::read_to_string(&file).is_ok_and(|text| text.contains("same_vibe"))
    })
    .await;
}

#[tokio::test]
async fn related_treats_missing_as_empty_and_the_feed_ranks_the_pool() {
    let script = Script::default()
        .on(&related(40), [status(404, "not_found")])
        .on("/me/likes/tracks?limit=100&page=0", [page([1, 2], false)])
        .on(&related(1), [page([5, 6], false)])
        .on(&related(2), [page([6, 7, 1], false)]);
    let rig = rig(script).await;
    rig.sign_in().await;
    open(
        &rig,
        json!({ "list": "related", "urn": urn(40), "limit": 10 }),
    )
    .await;
    let app = rig.app.clone();
    let list = format!("list:related:{}:10", urn(40));
    settle("related", move || {
        get(&app, &list).is_some_and(|view| view["updated_at"] != 0)
    })
    .await;
    assert!(view(&rig, &format!("related:{}:10", urn(40)))["error"].is_null());
    open(&rig, json!({ "list": "discover_feed" })).await;
    loaded(&rig, "discover_feed", 3).await;
    assert_eq!(view(&rig, "discover_feed")["items"][0], urn(6));
    assert_eq!(hits(&rig, "/tracks/"), 3);
}

fn release_page(ids: &[i64]) -> Reply {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let created = chrono::DateTime::from_timestamp_millis(now - 3_600_000)
        .unwrap()
        .to_rfc3339();
    let tracks: Vec<Value> = ids
        .iter()
        .map(|id| {
            let mut track = track_json(*id);
            track["created_at"] = json!(created);
            track
        })
        .collect();
    ok(&json!({ "collection": tracks, "has_more": false }).to_string())
}

#[tokio::test]
async fn the_release_watcher_announces_only_new_uploads() {
    let script = Script::default()
        .on("/me/subscription", [ok(r#"{"premium":true}"#)])
        .on(
            "/me/followings/tracks",
            [release_page(&[1]), release_page(&[1, 2])],
        );
    let timing = Timing {
        release_first: Duration::from_millis(40),
        release_every: Duration::from_millis(80),
        ..timing()
    };
    let rig = rig_with(script, timing, |_| {}).await;
    let bus = Mutex::new(rig.app.store().bus().subscribe());
    rig.sign_in().await;
    let announced = Mutex::new(Vec::new());
    settle("announcement", || {
        let mut seen = announced.lock().unwrap();
        while let Ok(change) = bus.lock().unwrap().try_recv() {
            if let Change::Event(event) = change
                && &*event.name == "library.releases"
            {
                seen.push(Value::clone(&event.payload));
            }
        }
        !seen.is_empty()
    })
    .await;
    let announced = announced.into_inner().unwrap();
    assert_eq!(
        announced,
        vec![json!({ "count": 1, "artists": ["artist 2"], "more": false, "urns": [urn(2)] })]
    );
    rig.call("settings.patch", json!({ "release_notifications": false }))
        .await;
    let file = rig.dir.path().join("state").join("releases_seen.json");
    settle("seen forgotten", || {
        std::fs::read_to_string(&file).is_ok_and(|text| !text.contains("tracks:1"))
    })
    .await;
}

#[tokio::test]
async fn toggling_hide_liked_refetches_home_wave() {
    let wave1: Vec<Value> = [1, 2].into_iter().map(track_json).collect();
    let wave2: Vec<Value> = [3, 4].into_iter().map(track_json).collect();
    let clusters1 = json!({ "clusters": [
        { "id": "wave", "track_ids": ["1", "2"], "tracks": wave1, "cursor": "w1" }
    ]});
    let clusters2 = json!({ "clusters": [
        { "id": "wave", "track_ids": ["3", "4"], "tracks": wave2, "cursor": "w2" }
    ]});
    let script = Script::default().on(
        "/recommendations",
        [ok(&clusters1.to_string()), ok(&clusters2.to_string())],
    );
    let rig = rig(script).await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "home_wave" })).await;
    loaded(&rig, "home_wave", 2).await;
    rig.call("settings.patch", json!({ "soundwave_hide_liked": true }))
        .await;
    let server = &rig.server;
    settle("hide_liked refetch", || {
        server
            .hits()
            .iter()
            .any(|hit| hit.path == "/recommendations?hide_listened=1&hide_liked=1")
    })
    .await;
}
