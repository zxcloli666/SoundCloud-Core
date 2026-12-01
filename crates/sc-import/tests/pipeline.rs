mod common;

use sc_api::testing::{Gate, Reply, Server};
use sc_import::{CHUNK_FAMILY, Endpoints, STATE_KEY};
use serde_json::{Value, json};

use common::{
    RigSpec, build_rig, build_rig_in, me_reply, slice, subscription_reply, track_json, wait_slice,
};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn streams_chunks_with_progress_stops_mid_run_and_resumes_after_restart() {
    let gate = Gate::closed();
    let gate_ref = gate.clone();

    let api = Server::start(move |hit| {
        let path = hit.path.split('?').next().unwrap_or("");
        match (hit.method.as_str(), path) {
            ("GET", "/me") => me_reply(true),
            ("GET", "/me/subscription") => subscription_reply(true),
            ("POST", "/tracks/match") => {
                let body: Value = serde_json::from_str(&hit.body).unwrap();
                let count = body["items"].as_array().unwrap().len();
                let is_second = count < 100;
                let offset = if is_second { 100 } else { 0 };
                let results: Vec<Value> = (0..count)
                    .map(|i| {
                        if i == 0 && !is_second {
                            json!({ "urn": null })
                        } else {
                            json!({ "urn": format!("soundcloud:tracks:{}", offset + i + 1) })
                        }
                    })
                    .collect();
                let reply = Reply::json(200, &json!({ "results": results }).to_string());
                if is_second {
                    reply.until(&gate_ref)
                } else {
                    reply
                }
            }
            ("GET", "/tracks") => Reply::json(
                200,
                &json!({ "collection": [track_json(2, "T2", "A2")] }).to_string(),
            ),
            ("GET", "/search/db/tracks") => Reply::json(
                200,
                &json!({ "collection": [track_json(777, "Found Manual", "Manual Artist")] })
                    .to_string(),
            ),
            _ => Reply::json(200, "{}"),
        }
    })
    .await;

    let lines: Vec<String> = (1..=120)
        .map(|i| format!("Artist {i} - Track {i}"))
        .collect();
    let text = lines.join("\n");

    let rig = build_rig(RigSpec::with_api(api.base.clone(), Endpoints::default())).await;
    rig.app
        .dispatch("import.start", json!({ "kind": "text", "text": text }))
        .await
        .unwrap();

    let mid = wait_slice(&rig.app, STATE_KEY, |v| {
        v["phase"] == "running" && v["rowCount"] == 100
    })
    .await;
    assert_eq!(mid["chunkCount"], 1);
    assert_eq!(mid["progress"]["current"], 100);
    assert_eq!(mid["progress"]["total"], 120);
    assert_eq!(mid["progress"]["found"], 99);
    assert_eq!(mid["progress"]["notFound"], 1);
    assert_eq!(
        slice(&rig.app, &format!("{CHUNK_FAMILY}0"))["rows"]
            .as_array()
            .unwrap()
            .len(),
        100
    );

    rig.app.dispatch("import.stop", Value::Null).await.unwrap();
    assert_eq!(slice(&rig.app, STATE_KEY)["phase"], "stopping");
    gate.open();

    let stopped = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    assert_eq!(stopped["rowCount"], 100);

    let search = rig
        .app
        .dispatch("import.find_tracks", json!({ "query": "Manual" }))
        .await
        .unwrap();
    assert_eq!(search[0]["urn"], "soundcloud:tracks:777");

    rig.app
        .dispatch(
            "import.set_match",
            json!({ "position": 0, "track": search[0] }),
        )
        .await
        .unwrap();
    assert_eq!(slice(&rig.app, STATE_KEY)["foundCount"], 100);
    assert_eq!(slice(&rig.app, STATE_KEY)["missedCount"], 0);

    let ver_before = rig.app.store().get(STATE_KEY).unwrap().version;
    rig.app
        .dispatch(
            "import.set_match",
            json!({ "position": 0, "trackUrn": "soundcloud:tracks:777" }),
        )
        .await
        .unwrap();
    rig.app
        .dispatch("import.close_dialog", Value::Null)
        .await
        .unwrap();
    assert_eq!(
        rig.app.store().get(STATE_KEY).unwrap().version,
        ver_before,
        "no-op updates must not write import.state"
    );

    rig.app
        .dispatch(
            "import.set_destination",
            json!({ "mode": "create", "name": "Resumed Mix" }),
        )
        .await
        .unwrap();
    rig.import.flush().await.unwrap();

    let dir = rig.dir;
    drop(rig.app);
    drop(rig.import);
    drop(rig.auth);
    drop(rig.library);

    let restarted = build_rig_in(
        dir,
        RigSpec::with_api(api.base.clone(), Endpoints::default()),
    )
    .await;
    let resumed = wait_slice(&restarted.app, STATE_KEY, |v| v["phase"] == "review").await;
    assert_eq!(resumed["phase"], "review");
    assert_eq!(resumed["rowCount"], 100);
    assert_eq!(resumed["foundCount"], 100);
    assert_eq!(resumed["destination"]["name"], "Resumed Mix");
    assert_eq!(
        slice(&restarted.app, &format!("{CHUNK_FAMILY}0"))["rows"][0]["urn"],
        "soundcloud:tracks:777"
    );
}
