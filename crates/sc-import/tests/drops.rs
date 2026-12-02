mod common;

use std::fs;
use std::time::Duration;

use sc_api::testing::{Reply, Server};
use sc_app::Change;
use sc_import::{Endpoints, NOTICE_EVENT, STATE_KEY};
use serde_json::{Value, json};
use tokio::time::timeout;

use common::{RigSpec, build_rig, me_reply, slice, subscription_reply, wait_slice};

async fn rig() -> common::Rig {
    let api = Server::start(|hit| match hit.path.split('?').next().unwrap_or("") {
        "/me" => me_reply(true),
        "/me/subscription" => subscription_reply(true),
        _ => Reply::json(200, "{}"),
    })
    .await;
    build_rig(RigSpec::with_api(api.base.clone(), Endpoints::default())).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_bad_dropped_file_emits_the_notice_and_keeps_the_dialog_closed() {
    let rig = rig().await;
    let mut bus = rig.app.store().bus().subscribe();

    let wrong_type = rig.dir.path().join("cover.png");
    fs::write(&wrong_type, "x").unwrap();
    let too_big = rig.dir.path().join("huge.txt");
    fs::write(&too_big, vec![b'a'; 2 * 1024 * 1024 + 1]).unwrap();
    let missing = rig.dir.path().join("gone.csv");

    for path in [too_big, missing] {
        assert!(rig.import.drop_list(&[wrong_type.clone(), path]).await);
        let notice = timeout(Duration::from_secs(5), async {
            loop {
                if let Ok(Change::Event(event)) = bus.recv().await
                    && &*event.name == NOTICE_EVENT
                {
                    return (*event.payload).clone();
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(
            notice,
            json!({ "kind": "listFileError", "code": "bad_file" })
        );
        let state = slice(&rig.app, STATE_KEY);
        assert_eq!(state["dialogOpen"], false);
        assert_eq!(state["prefill"], Value::Null);
    }

    assert!(!rig.import.drop_list(&[wrong_type]).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_good_dropped_file_opens_the_dialog_with_its_text() {
    let rig = rig().await;
    let list = rig.dir.path().join("Tracks.CSV");
    fs::write(&list, "Daft Punk,One More Time\nMoby,Porcelain\n").unwrap();

    assert!(rig.import.drop_list(&[list]).await);

    let state = wait_slice(&rig.app, STATE_KEY, |v| v["dialogOpen"] == true).await;
    assert_eq!(state["prefill"]["tab"], "text");
    assert!(
        state["prefill"]["value"]
            .as_str()
            .unwrap()
            .contains("Porcelain")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_drag_hint_follows_list_files_and_clears_on_leave_and_drop() {
    let rig = rig().await;
    let list = rig.dir.path().join("tracks.txt");
    fs::write(&list, "Moby - Porcelain\n").unwrap();
    let image = rig.dir.path().join("cover.png");

    rig.import.drag_enter(std::slice::from_ref(&image));
    assert_eq!(slice(&rig.app, STATE_KEY)["dropping"], false);

    rig.import.drag_enter(&[image, list.clone()]);
    assert_eq!(slice(&rig.app, STATE_KEY)["dropping"], true);

    rig.import.drag_leave();
    assert_eq!(slice(&rig.app, STATE_KEY)["dropping"], false);

    rig.import.drag_enter(std::slice::from_ref(&list));
    assert_eq!(slice(&rig.app, STATE_KEY)["dropping"], true);
    rig.import.drop_list(&[list]).await;
    assert_eq!(slice(&rig.app, STATE_KEY)["dropping"], false);
}
