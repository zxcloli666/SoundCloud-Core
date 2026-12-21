use crate::common;

use std::sync::Mutex;
use std::time::Duration;

use common::{
    Rig, Script, get, loaded, ok, open, page, rig, rig_with, settle, status, timing, track_json,
};
use sc_app::Change;
use sc_library::Timing;
use serde_json::{Value, json};

fn hits(rig: &Rig, start: &str) -> Vec<String> {
    rig.server
        .hits()
        .iter()
        .map(|hit| hit.path.clone())
        .filter(|path| path.starts_with(start))
        .collect()
}

fn view(rig: &Rig, list: &str) -> Value {
    get(&rig.app, &format!("list:{list}")).unwrap_or(Value::Null)
}

#[tokio::test]
async fn search_pages_by_query_and_short_queries_stay_idle() {
    let script = Script::default()
        .on(
            "/search/db/tracks?limit=20&page=0&q=lo",
            [page([1, 2], true)],
        )
        .on("/search/db/tracks?limit=20&page=1&q=lo", [page([3], false)]);
    let rig = rig(script).await;
    rig.sign_in().await;
    let key = json!({ "list": "search_tracks", "mode": "catalog", "q": "  lo " });
    assert_eq!(
        open(&rig, key.clone()).await,
        "list:search_tracks:catalog:lo:"
    );
    loaded(&rig, "search_tracks:catalog:lo:", 2).await;
    rig.call("library.more", json!({ "key": key })).await;
    loaded(&rig, "search_tracks:catalog:lo:", 3).await;
    let short = json!({ "list": "search_tracks", "mode": "catalog", "q": "a" });
    open(&rig, short).await;
    let strip =
        json!({ "list": "search_strip", "source": "soundcloud", "kind": "artists", "q": "lofi" });
    open(&rig, strip).await;
    let app = rig.app.clone();
    settle("idle lists", move || {
        [
            "search_tracks:catalog:a:",
            "search_strip:soundcloud:artists:lofi",
        ]
        .iter()
        .all(|list| {
            get(&app, &format!("list:{list}"))
                .is_some_and(|view| view["updated_at"] != 0 && view["fetching"] == false)
        })
    })
    .await;
    assert_eq!(view(&rig, "search_tracks:catalog:a:")["items"], json!([]));
    assert_eq!(hits(&rig, "/search/db/tracks").len(), 2);
    assert!(hits(&rig, "/artists").is_empty());
    let found = rig
        .call("library.filter", json!({ "key": key, "q": "TRACK 3" }))
        .await;
    assert_eq!(found, json!(["soundcloud:tracks:3"]));
}

#[tokio::test]
async fn a_busy_search_retries_once_then_names_the_trouble() {
    let script = Script::default().on("/search/db/playlists", [status(503, "search_busy")]);
    let rig = rig(script).await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "search_playlists", "q": "rock" })).await;
    let app = rig.app.clone();
    settle("search error", move || {
        get(&app, "list:search_playlists:rock:").is_some_and(|view| !view["error"].is_null())
    })
    .await;
    let error = &view(&rig, "search_playlists:rock:")["error"];
    assert_eq!(error["trouble"], "busy");
    assert_eq!(error["code"], "search_busy");
    assert_eq!(hits(&rig, "/search/db/playlists").len(), 2);
}

#[tokio::test]
async fn vibe_search_polls_while_the_index_prepares() {
    let preparing = ok(r#"{"items":[],"atmosphere":{"topGenres":[]},"status":"preparing"}"#);
    let ready = json!({
        "items": [track_json(1), track_json(2)],
        "atmosphere": { "topGenres": ["phonk"] },
        "status": "ready",
    });
    let script = Script::default()
        .on(
            "/search/vibe?q=night&limit=48",
            [preparing.clone(), preparing.clone(), ok(&ready.to_string())],
        )
        .on("/search/vibe?q=slow&limit=48", [preparing]);
    let timing = Timing {
        vibe_poll: Duration::from_millis(30),
        ..timing()
    };
    let rig = rig_with(script, timing, |_| {}).await;
    rig.sign_in().await;
    open(
        &rig,
        json!({ "list": "search_tracks", "mode": "vibe", "q": "night" }),
    )
    .await;
    loaded(&rig, "search_tracks:vibe:night:", 2).await;
    let page = &view(&rig, "search_tracks:vibe:night:")["page"];
    assert_eq!(page["genres"], json!(["phonk"]));
    assert_eq!(page["preparing"], false);
    assert_eq!(hits(&rig, "/search/vibe?q=night").len(), 3);
    open(
        &rig,
        json!({ "list": "search_tracks", "mode": "vibe", "q": "slow" }),
    )
    .await;
    let app = rig.app.clone();
    settle("slow vibe", move || {
        get(&app, "list:search_tracks:vibe:slow:").is_some_and(|view| view["page"]["slow"] == true)
    })
    .await;
    assert_eq!(hits(&rig, "/search/vibe?q=slow").len(), 7);
}

#[tokio::test]
async fn search_history_and_prefs_come_from_the_old_app_and_persist() {
    let rig = rig_with(Script::default(), timing(), |data| {
        std::fs::create_dir_all(data).unwrap();
        let history = r#"{"state":{"queries":["old"]},"version":0}"#;
        std::fs::write(data.join("sc-search-history.json"), history).unwrap();
        let prefs = r#"{"state":{"mode":"vibe","view":"moments","layout":"list"},"version":1}"#;
        std::fs::write(data.join("sc-search-prefs.json"), prefs).unwrap();
    })
    .await;
    let state = get(&rig.app, "library.search").unwrap();
    assert_eq!(state["history"], json!(["old"]));
    assert_eq!(
        state["prefs"],
        json!({ "mode": "vibe", "view": "moments", "layout": "list" })
    );
    rig.call("library.search_remember", json!({ "q": "  new " }))
        .await;
    rig.call("library.search_remember", json!({ "q": "old" }))
        .await;
    assert_eq!(
        get(&rig.app, "library.search").unwrap()["history"],
        json!(["old", "new"])
    );
    rig.call("library.search_forget", json!({ "q": "new" }))
        .await;
    rig.call("library.search_prefs", json!({ "mode": "soundcloud" }))
        .await;
    rig.call(
        "library.search_from",
        json!({ "urn": "soundcloud:tracks:4" }),
    )
    .await;
    let state = get(&rig.app, "library.search").unwrap();
    assert_eq!(state["history"], json!(["old"]));
    assert_eq!(state["prefs"]["mode"], "soundcloud");
    assert_eq!(state["prefs"]["view"], "moments");
    assert_eq!(state["from"], "soundcloud:tracks:4");
    let file = rig.dir.path().join("state").join("search.json");
    settle("search doc", || {
        std::fs::read_to_string(&file).is_ok_and(|text| text.contains("soundcloud"))
    })
    .await;
}

#[tokio::test]
async fn the_discover_catalog_pages_by_cursor_up_to_the_cap() {
    let artist = |at: usize| {
        let body = json!({
            "items": [{ "id": format!("a{at}"), "name": format!("Artist {at}"), "monthly_listeners": 10 }],
            "next_cursor": format!("c{at}"),
        });
        ok(&body.to_string())
    };
    let script = Script::default().on("/discover/artists", (1..=5).map(artist));
    let rig = rig(script).await;
    rig.sign_in().await;
    let key = json!({ "list": "discover_artists", "sort": "popular", "tag": "all", "q": "x" });
    let family = open(&rig, key.clone()).await;
    assert_eq!(family, "list:discover_artists:popular::");
    loaded(&rig, "discover_artists:popular::", 1).await;
    for count in 2..=5 {
        rig.call("library.more", json!({ "key": key })).await;
        loaded(&rig, "discover_artists:popular::", count).await;
    }
    let shown = view(&rig, "discover_artists:popular::");
    assert_eq!(
        (shown["capped"].clone(), shown["more"].clone()),
        (json!(true), json!(false))
    );
    assert_eq!(shown["kind"], "catalog_artist");
    let paths = hits(&rig, "/discover/artists");
    assert_eq!(paths[0], "/discover/artists?sort=popular&limit=80");
    assert_eq!(
        paths[1],
        "/discover/artists?sort=popular&cursor=c1&limit=80"
    );
    let entity = get(&rig.app, "catalog_artist:a1").unwrap();
    assert_eq!(entity["monthly_listeners"], 10);
}

#[tokio::test]
async fn fast_typing_settles_one_query_so_one_search_runs() {
    let script = Script::default().on(
        "/search/db/tracks?limit=20&page=0&q=lofi",
        [page([1], false)],
    );
    let timing = Timing {
        search_debounce: Duration::from_secs(1),
        ..timing()
    };
    let rig = rig_with(script, timing, |_| {}).await;
    rig.sign_in().await;
    let bus = Mutex::new(rig.app.store().bus().subscribe());
    for text in ["l", "lo", "lof", "lofi "] {
        rig.call("library.type", json!({ "box": "search", "text": text }))
            .await;
    }
    assert_eq!(
        get(&rig.app, "library.search").unwrap()["typed"]["text"],
        "lofi "
    );
    let settled = Mutex::new(Vec::<String>::new());
    settle("settled query", || {
        let mut seen = settled.lock().unwrap();
        while let Ok(change) = bus.lock().unwrap().try_recv() {
            let Change::Slice(slice) = change else {
                continue;
            };
            let value = slice.value["typed"]["settled"].as_str().unwrap_or_default();
            if &*slice.key == "library.search"
                && !value.is_empty()
                && seen.last().map(String::as_str) != Some(value)
            {
                seen.push(value.to_string());
            }
        }
        !seen.is_empty()
    })
    .await;
    let queries = settled.lock().unwrap().clone();
    assert_eq!(queries, vec!["lofi".to_string()]);
    for q in &queries {
        open(
            &rig,
            json!({ "list": "search_tracks", "mode": "catalog", "q": q }),
        )
        .await;
    }
    loaded(&rig, "search_tracks:catalog:lofi:", 1).await;
    assert_eq!(hits(&rig, "/search/db/tracks").len(), 1);
    rig.call(
        "library.type",
        json!({ "box": "discover", "text": " ab ", "now": true }),
    )
    .await;
    let discover = &get(&rig.app, "library.search").unwrap()["discover"];
    assert_eq!(discover, &json!({ "text": " ab ", "settled": "ab" }));
}
