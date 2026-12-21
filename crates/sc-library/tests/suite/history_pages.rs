use crate::common;

use common::{
    Rig, Script, current, encoded, get, loaded, ok, open, page, playlist_urn, rig, settle, urn,
};
use serde_json::{Value, json};

fn view(rig: &Rig, list: &str) -> Value {
    get(&rig.app, &format!("list:{list}")).unwrap_or(Value::Null)
}

async fn page_of(rig: &Rig, list: &str) -> Value {
    let app = rig.app.clone();
    let key = format!("list:{list}");
    settle(&key.clone(), move || {
        get(&app, &key).is_some_and(|view| !view["page"].is_null())
    })
    .await;
    view(rig, list)["page"].clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn listening_stats_fill_the_charts_play_the_top_and_follow_a_history_clear() {
    let stats = json!({
        "period": "week",
        "unit": "day",
        "from": "2026-11-23",
        "to": "2026-11-29",
        "totals": { "plays": 30, "listenedMs": 600000, "tracks": 5, "artists": 3 },
        "previous": { "plays": 20, "listenedMs": 600000, "tracks": 10, "artists": 0 },
        "topTracks": [
            { "trackUrn": urn(1), "title": "track 1", "artistName": "artist 1", "duration": 180000, "plays": 10, "listenedMs": 1000 },
            { "trackUrn": urn(9), "title": "gone", "artistName": "x", "artistUrn": "soundcloud:users:9", "duration": 1000, "plays": 3, "listenedMs": 500 },
        ],
        "topArtists": [{ "artistName": "artist 1", "plays": 10, "tracks": 1, "listenedMs": 1000 }],
        "timeline": [{ "date": "2026-11-24", "plays": 5, "listenedMs": 1000 }],
        "rhythm": [
            { "weekday": 1, "hour": 2, "plays": 5 },
            { "weekday": 3, "hour": 9, "plays": 2 },
            { "weekday": 9, "hour": 2, "plays": 100 },
        ],
    });
    let stats_path = "/history/stats?period=week&utcOffset=180";
    let rig = rig(Script::default()
        .on(stats_path, [ok(&stats.to_string())])
        .on("DELETE /history", [ok("{}")]))
    .await;
    rig.sign_in().await;
    let key = json!({ "list": "stats", "period": "week", "offset": 180 });
    open(&rig, key.clone()).await;
    let page = page_of(&rig, "stats:week:180").await;
    let stats = &page["stats"];
    assert_eq!(page["page"], "stats");
    assert_eq!(stats["bars"].as_array().unwrap().len(), 7);
    assert_eq!(
        stats["bars"][1],
        json!({ "key": "2026-11-24", "plays": 5, "listened_ms": 1000 })
    );
    assert_eq!(
        stats["delta"],
        json!({ "plays": 50, "listened_ms": 0, "tracks": -50, "artists": null })
    );
    assert_eq!(stats["rhythm"]["total"], 7);
    assert_eq!(stats["rhythm"]["max"], 5);
    assert_eq!(stats["rhythm"]["peak_hour"], 2);
    assert_eq!(stats["rhythm"]["peak_weekday"], 0);
    assert_eq!(stats["rhythm"]["kind"], "night");
    assert_eq!(stats["top_tracks"][1]["track_urn"], urn(9));
    let played = rig
        .call("library.play", json!({ "key": key, "start": urn(9) }))
        .await;
    assert_eq!(played, json!(true));
    assert_eq!(current(&rig.player), Some(9));
    assert_eq!(rig.player.tracks().len(), 2);
    assert_eq!(rig.player.current().unwrap().user.username, "x");
    assert_eq!(
        rig.call("library.clear_history", json!(null)).await,
        json!(true)
    );
    settle("stats refetched", || rig.hits("/history/stats") == 2).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_history_tab_plays_from_the_picked_entry() {
    let entry = |id: &str, track: i64| {
        json!({
            "id": id,
            "trackUrn": urn(track),
            "title": format!("track {track}"),
            "artistName": format!("artist {track}"),
            "duration": 180000,
            "playedAt": "2026-11-30T09:00:00Z",
        })
    };
    let history = json!({
        "collection": [entry("h1", 1), entry("h2", 2), entry("h3", 1)],
        "total": 3,
    });
    let rig =
        rig(Script::default().on("/history?limit=50&offset=0", [ok(&history.to_string())])).await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "history" })).await;
    loaded(&rig, "history", 3).await;
    let played = rig
        .call(
            "library.play",
            json!({ "key": { "list": "history" }, "start": "h3" }),
        )
        .await;
    assert_eq!(played, json!(true));
    assert_eq!(current(&rig.player), Some(1));
    assert_eq!(rig.player.tracks().len(), 3);
    assert_eq!(view(&rig, "history")["kind"], "history");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_playlist_head_loads_only_the_first_track() {
    let path = format!(
        "/playlists/{}/tracks?limit=1&page=0",
        encoded(&playlist_urn(1))
    );
    let rig = rig(Script::default().on(&path, [page([6], true)])).await;
    rig.sign_in().await;
    open(
        &rig,
        json!({ "list": "playlist_head", "urn": playlist_urn(1) }),
    )
    .await;
    let list = format!("playlist_head:{}", playlist_urn(1));
    loaded(&rig, &list, 1).await;
    assert_eq!(rig.items(&list), [urn(6)]);
    assert_eq!(view(&rig, &list)["more"], false);
}
