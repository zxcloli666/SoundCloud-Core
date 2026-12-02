mod common;

use common::{Rig, Script, get, hit_body, ok, rig, settle, track_json, urn};
use serde_json::{Value, json};

fn hits(rig: &Rig, start: &str) -> usize {
    rig.server
        .hits()
        .iter()
        .filter(|hit| hit.path.starts_with(start))
        .count()
}

#[tokio::test]
async fn play_station_loads_home_wave_from_cold_start_and_plays_chosen_cluster() {
    let wave: Vec<Value> = (1..=5).map(track_json).collect();
    let clusters = json!({ "clusters": [
        { "id": "wave", "track_ids": ["1", "2", "3", "4", "5"], "tracks": wave, "cursor": "w1" },
        { "id": "fresh_drops", "track_ids": ["6", "7"], "tracks": [track_json(6), track_json(7)] },
    ]});
    let script = Script::default()
        .on("/recommendations", [ok(&clusters.to_string())])
        .on("POST /recommendations/feedback", [ok("{}")]);
    let rig = rig(script).await;

    assert_eq!(
        rig.call("library.play_station", json!({ "station": "freshDrops" }))
            .await,
        false
    );
    assert_eq!(hits(&rig, "/recommendations"), 0);

    rig.sign_in().await;
    assert_eq!(
        rig.call("library.play_station", json!({ "station": "freshDrops" }))
            .await,
        true
    );
    let queue = get(&rig.app, "player.queue").unwrap();
    assert_eq!(queue["tracks"], json!([urn(6), urn(7)]));
    assert_eq!(
        get(&rig.app, "library.home").unwrap(),
        json!({ "station": "freshDrops", "active": "freshDrops" })
    );
    let server = &rig.server;
    settle("station click feedback", || {
        server.count("/recommendations/feedback") > 0
    })
    .await;
    let click = hit_body(&rig, "POST", "/recommendations/feedback");
    assert_eq!(
        click[0],
        json!({ "clusterId": "fresh_drops", "type": "click" })
    );

    assert_eq!(
        rig.call("library.play_station", json!({ "station": "deepCuts" }))
            .await,
        false
    );

    assert_eq!(
        rig.call("library.play_station", json!({ "station": "wave" }))
            .await,
        true
    );
    let wave_queue = get(&rig.app, "player.queue").unwrap();
    assert_eq!(wave_queue["context"]["kind"], "wave");
    assert_eq!(wave_queue["tracks"][0], urn(1));
    assert_eq!(get(&rig.app, "library.home").unwrap()["station"], "wave");
}
