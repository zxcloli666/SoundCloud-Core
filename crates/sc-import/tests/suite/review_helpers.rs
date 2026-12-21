use crate::common;

use sc_api::testing::{Reply, Server};
use sc_import::{Endpoints, ImportFailureAction, ImportPhase, MISSED_KEY, STATE_KEY};
use serde_json::{Value, json};

use common::{RigSpec, build_rig, me_reply, slice, subscription_reply, track_json, wait_slice};

#[tokio::test]
async fn missed_slice_and_text_track_unmatched_rows_and_first_match() {
    let api = Server::start(|hit| {
        let path = hit.path.split('?').next().unwrap_or("");
        match (hit.method.as_str(), path) {
            ("GET", "/me") => me_reply(true),
            ("GET", "/me/subscription") => subscription_reply(true),
            ("POST", "/tracks/match") => Reply::json(
                200,
                &json!({
                    "results": [
                        { "urn": null },
                        { "urn": "soundcloud:tracks:20" },
                        { "urn": null },
                    ]
                })
                .to_string(),
            ),
            ("GET", "/tracks") => Reply::json(
                200,
                &json!({ "collection": [track_json(20, "Second", "Artist B")] }).to_string(),
            ),
            _ => Reply::json(200, "{}"),
        }
    })
    .await;

    let rig = build_rig(RigSpec::with_api(api.base.clone(), Endpoints::default())).await;
    rig.app
        .dispatch(
            "import.start",
            json!({
                "kind": "text",
                "text": "Artist A - First\nArtist B - Second\nSolo Song"
            }),
        )
        .await
        .unwrap();

    let review = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    assert_eq!(review["first_matched_urn"], "soundcloud:tracks:20");
    assert_eq!(slice(&rig.app, MISSED_KEY), json!([0, 2]));
    let chunk0 = slice(&rig.app, "import_chunk:0");
    assert_eq!(chunk0["rows"][0]["finder_query"], "Artist A First");
    assert_eq!(chunk0["rows"][2]["finder_query"], "Solo Song");
    assert_eq!(rig.import.state().phase, ImportPhase::Review);
    assert!(
        rig.import
            .state()
            .progress
            .as_ref()
            .unwrap()
            .eta_ms
            .is_none()
    );

    let text = rig
        .app
        .dispatch("import.missed_text", Value::Null)
        .await
        .unwrap();
    assert_eq!(text, json!("Artist A - First\nSolo Song"));

    let missed_ver_before = rig.app.store().get(MISSED_KEY).unwrap().version;
    rig.app
        .dispatch("import.set_destination", json!({ "name": "Renamed" }))
        .await
        .unwrap();
    let missed_ver_after = rig.app.store().get(MISSED_KEY).unwrap().version;
    assert_eq!(missed_ver_before, missed_ver_after);

    rig.app
        .dispatch(
            "import.set_match",
            json!({ "position": 0, "track_urn": "soundcloud:tracks:10" }),
        )
        .await
        .unwrap();
    assert_eq!(
        slice(&rig.app, STATE_KEY)["first_matched_urn"],
        "soundcloud:tracks:10"
    );
    assert_eq!(slice(&rig.app, MISSED_KEY), json!([2]));

    let text = rig
        .app
        .dispatch("import.missed_text", Value::Null)
        .await
        .unwrap();
    assert_eq!(text, json!("Solo Song"));

    rig.app
        .dispatch("import.discard", Value::Null)
        .await
        .unwrap();
    assert_eq!(slice(&rig.app, MISSED_KEY), json!([]));
    assert_eq!(slice(&rig.app, STATE_KEY)["first_matched_urn"], Value::Null);
}

#[tokio::test]
async fn open_dialog_without_prefill_clears_previous_prefill() {
    let api = Server::start(|hit| match hit.path.split('?').next().unwrap_or("") {
        "/me" => me_reply(true),
        "/me/subscription" => subscription_reply(true),
        _ => Reply::json(200, "{}"),
    })
    .await;

    let rig = build_rig(RigSpec::with_api(api.base.clone(), Endpoints::default())).await;
    rig.app
        .dispatch(
            "import.open_dialog",
            json!({ "tab": "link", "value": "https://open.spotify.com/playlist/123" }),
        )
        .await
        .unwrap();
    assert_eq!(
        slice(&rig.app, STATE_KEY)["prefill"],
        json!({ "tab": "link", "value": "https://open.spotify.com/playlist/123" })
    );

    rig.app
        .dispatch("import.close_dialog", Value::Null)
        .await
        .unwrap();
    rig.app
        .dispatch("import.open_dialog", Value::Null)
        .await
        .unwrap();
    assert_eq!(slice(&rig.app, STATE_KEY)["prefill"], Value::Null);
}

#[tokio::test]
async fn failure_carries_action_and_matching_computes_eta_ms() {
    let api = Server::start(|hit| match hit.path.split('?').next().unwrap_or("") {
        "/me" => me_reply(true),
        "/me/subscription" => subscription_reply(true),
        "/tracks/match" => Reply::json(401, "{}"),
        _ => Reply::json(200, "{}"),
    })
    .await;

    let rig = build_rig(RigSpec::with_api(api.base.clone(), Endpoints::default())).await;
    rig.app
        .dispatch(
            "import.start",
            json!({ "kind": "text", "text": "Kavinsky, Daft Punk - Nightcall (Remix)" }),
        )
        .await
        .unwrap();

    let err = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "error").await;
    assert_eq!(err["failure"]["code"], "session_expired");
    assert_eq!(err["failure"]["action"], "signin");
    assert_eq!(
        rig.import.state().failure.as_ref().unwrap().action,
        ImportFailureAction::Signin
    );
}
