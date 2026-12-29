use super::*;

#[tokio::test]
async fn manual_wave_refresh_continues_without_replacing_playback() {
    let wave: Vec<Value> = (1..=5).map(track_json).collect();
    let clusters = json!({ "clusters": [
        { "id": "wave", "track_ids": ["1","2","3","4","5"], "tracks": wave, "cursor":"w1" },
        { "id": "fresh_drops", "track_ids":["6"], "tracks":[track_json(6)] }
    ]});
    let tracks: Vec<Value> = [2, 7, 7, 8]
        .into_iter()
        .map(|id| json!({"id":id,"urn":urn(id),"track":track_json(id)}))
        .collect();
    let batch = json!({"tracks":tracks,"cursor":"w2"});
    let rig = rig(Script::default()
        .on("/recommendations", [ok(&clusters.to_string())])
        .on("/recommendations/wave", [ok(&batch.to_string())])
        .on("POST /recommendations/feedback", [ok("{}")]))
    .await;
    rig.sign_in().await;
    rig.library.open(sc_library::ListKey::HomeWave);
    settle("first page", || {
        get(&rig.app, "list:home_wave").is_some_and(|v| v["items"][0] == urn(1))
    })
    .await;
    assert!(
        rig.library
            .play_station(sc_library::ClusterId::FreshDrops)
            .await
    );
    let queue = get(&rig.app, "player.queue").unwrap();
    rig.library.refresh_home_wave();
    settle("new page", || {
        get(&rig.app, "list:home_wave").is_some_and(|v| v["items"] == json!([urn(7), urn(8)]))
    })
    .await;
    assert_eq!(
        get(&rig.app, "player.queue").unwrap()["tracks"],
        queue["tracks"]
    );
    assert_eq!(
        get(&rig.app, "list:home_wave").unwrap()["page"]["clusters"][1]["tracks"],
        json!([urn(6)])
    );
    assert!(
        rig.server
            .hits()
            .iter()
            .any(|hit| hit.path.contains("cursor=w1"))
    );
}

#[tokio::test]
async fn refreshing_a_station_preserves_wave_and_queue() {
    let first = json!({"clusters":[
        {"id":"wave","track_ids":["1","2","3","4","5"],"tracks":(1..=5).map(track_json).collect::<Vec<_>>()},
        {"id":"fresh_drops","track_ids":["6","7","8"],"tracks":[track_json(6)]}
    ]});
    let next = json!({"clusters":[
        {"id":"wave","track_ids":["1","2","3","4","5"],"tracks":(10..=14).map(track_json).collect::<Vec<_>>()},
        {"id":"fresh_drops","track_ids":["6","7","8"],"tracks":[track_json(1),track_json(6),track_json(7),track_json(7),track_json(8)]}
    ]});
    let unchanged = json!({"clusters":[
        {"id":"wave","track_ids":["1","2","3","4","5"],"tracks":(1..=5).map(track_json).collect::<Vec<_>>()},
        {"id":"fresh_drops","track_ids":["7","8"],"tracks":[track_json(7),track_json(8)]}
    ]});
    let rig = rig(Script::default()
        .on(
            "/recommendations",
            [
                ok(&first.to_string()),
                ok(&next.to_string()),
                ok(&unchanged.to_string()),
            ],
        )
        .on("POST /recommendations/feedback", [ok("{}")]))
    .await;
    rig.sign_in().await;
    rig.library.open(sc_library::ListKey::HomeWave);
    settle("home", || {
        get(&rig.app, "list:home_wave").is_some_and(|v| v["items"][0] == urn(1))
    })
    .await;
    assert!(
        rig.library
            .play_station(sc_library::ClusterId::FreshDrops)
            .await
    );
    let queue = get(&rig.app, "player.queue").unwrap()["tracks"].clone();
    assert!(
        rig.library
            .refresh_home_station(sc_library::ClusterId::FreshDrops)
    );
    settle("station", || {
        get(&rig.app, "list:home_wave")
            .is_some_and(|v| v["page"]["clusters"][1]["tracks"] == json!([urn(7), urn(8)]))
    })
    .await;
    let view = get(&rig.app, "list:home_wave").unwrap();
    assert_eq!(
        view["page"]["clusters"][0]["tracks"],
        json!((1..=5).map(urn).collect::<Vec<_>>())
    );
    assert_eq!(get(&rig.app, "player.queue").unwrap()["tracks"], queue);
    assert!(
        rig.library
            .refresh_home_station(sc_library::ClusterId::FreshDrops)
    );
    settle("refresh finished", || {
        rig.server
            .hits()
            .iter()
            .filter(|h| h.path.starts_with("/recommendations?") || h.path == "/recommendations")
            .count()
            == 3
            && get(&rig.app, "list:home_wave").is_some_and(|v| v["fetching"] == false)
    })
    .await;
    assert_eq!(get(&rig.app, "player.queue").unwrap()["tracks"], queue);
    assert_eq!(
        get(&rig.app, "list:home_wave").unwrap()["page"]["clusters"][1]["tracks"],
        json!([urn(7), urn(8)])
    );
    assert!(get(&rig.app, "list:home_wave").unwrap()["error"].is_null());
}

#[tokio::test]
async fn station_refresh_reports_missing_or_busy_home() {
    let gate = sc_api::testing::Gate::closed();
    let rig = rig(Script::default().on("/recommendations", [ok("{}").until(&gate)])).await;
    let station = sc_library::ClusterId::FreshDrops;
    assert!(!rig.library.refresh_home_station(station));
    rig.sign_in().await;
    assert!(!rig.library.refresh_home_station(station));
    rig.library.open(sc_library::ListKey::HomeWave);
    assert!(!rig.library.refresh_home_station(station));
    gate.open();
}

#[tokio::test]
async fn station_response_keeps_the_wave_tail_that_advanced_in_flight() {
    let gate = sc_api::testing::Gate::closed();
    let first = json!({"clusters":[
        {"id":"wave","tracks":(1..=10).map(track_json).collect::<Vec<_>>()},
        {"id":"fresh_drops","tracks":[track_json(11)]}
    ]});
    let next = json!({"clusters":[{"id":"fresh_drops","tracks":[track_json(12)]}]});
    let rig = rig(Script::default()
        .on(
            "/recommendations",
            [ok(&first.to_string()), ok(&next.to_string()).until(&gate)],
        )
        .on("POST /recommendations/wave/feedback", [ok("{}")]))
    .await;
    rig.sign_in().await;
    let key = sc_library::ListKey::HomeWave;
    rig.library.open(key.clone());
    settle("home", || {
        get(&rig.app, "list:home_wave").is_some_and(|v| v["items"][0] == urn(1))
    })
    .await;
    assert!(rig.library.play(&key, None, false).await);
    assert!(
        rig.library
            .refresh_home_station(sc_library::ClusterId::FreshDrops)
    );
    settle("request", || hits(&rig, "/recommendations?") == 2).await;
    rig.player.play_index(1);
    settle("advanced", || {
        get(&rig.app, "list:home_wave").is_some_and(|v| v["items"][0] == urn(2))
    })
    .await;
    gate.open();
    settle("merged", || {
        get(&rig.app, "list:home_wave")
            .is_some_and(|v| v["page"]["clusters"][1]["tracks"][0] == urn(12))
    })
    .await;
    let view = get(&rig.app, "list:home_wave").unwrap();
    assert_eq!(view["items"][0], urn(2));
    assert_eq!(view["items"], view["page"]["clusters"][0]["tracks"]);
}
