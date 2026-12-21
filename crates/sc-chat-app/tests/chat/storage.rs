use sc_chat::testkit::{START_MS, Step};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{QUOTA, Rig, TestVault, config, id, peer_seed};

const WINDOW_MS: u64 = 20_000;

fn file(n: u128) -> Uuid {
    Uuid::from_u128(0x5100 + n)
}

fn item(n: u128) -> Value {
    json!({
        "id": file(n),
        "kind": "image",
        "conversation_id": id(1),
        "thumb_id": null,
        "bytes": 1_000 * n,
        "status": "attached",
        "chats": 1,
        "created_at": START_MS - 1_000 * n as i64,
    })
}

fn ids(storage: &Value) -> Vec<Uuid> {
    storage["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| serde_json::from_value(item["id"].clone()).unwrap())
        .collect()
}

fn answer(used: u64) -> Value {
    json!({"deleted": 2, "freed": 0, "restored": 2, "missed": 0, "used": used, "quota": QUOTA})
}

async fn storage(rig: &Rig, what: &str, done: impl Fn(&Value) -> bool) -> Value {
    rig.until("chat.storage", what, done).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn storage_pages_deletes_undoes_and_commits_on_the_held_clock() {
    let rig = Rig::build(TestVault::default(), false).await;
    let mut slow = config(true);
    slow["media"]["limits"]["restore_window_s"] = json!(WINDOW_MS / 1_000);
    rig.server.json("GET", "/chat/config", slow);
    rig.seed(peer_seed());
    rig.go().await;
    rig.server.json(
        "GET",
        "/chat/media/usage",
        json!({"bytes": 10_000, "reserved": 0, "quota": QUOTA, "files": 4}),
    );
    rig.server.json(
        "GET",
        "/chat/media/mine",
        json!({"items": [item(1), item(2), item(3)], "next_cursor": "c2"}),
    );
    rig.server.json(
        "GET",
        "/chat/media/mine",
        json!({"items": [item(4)], "next_cursor": null}),
    );

    rig.call("chat.storage_open", json!({})).await;
    let shelf = storage(&rig, "the first page", |s| {
        s["items"].as_array().unwrap().len() == 3
    })
    .await;
    assert_eq!(shelf["used"], 10_000);
    assert_eq!(shelf["files"], 4);
    assert_eq!(shelf["more"], true);
    assert_eq!(
        shelf["items"][0]["thumb"],
        format!("/m/chatmedia/{}/thumb", file(1))
    );
    rig.call("chat.storage_more", Value::Null).await;
    let shelf = storage(&rig, "the last page", |s| s["more"] == false).await;
    assert_eq!(ids(&shelf), [file(1), file(2), file(3), file(4)]);

    rig.call(
        "chat.storage_select",
        json!({"ids": [file(1), file(3), Uuid::nil()], "on": true}),
    )
    .await;
    storage(&rig, "two picked", |s| {
        s["selected"] == json!([file(1), file(3)])
    })
    .await;
    rig.server.json("POST", "/chat/media/delete", answer(6_000));
    rig.call("chat.storage_delete", json!({})).await;
    let held = storage(&rig, "the undo bar", |s| s["undo_count"] == 2).await;
    assert_eq!(ids(&held), [file(2), file(4)]);
    assert_eq!(held["undo_until"], START_MS + WINDOW_MS as i64);
    rig.clock.napping("the undo timer", WINDOW_MS).await;
    assert_eq!(held["selected"], json!([]));
    assert_eq!(held["used"], 6_000);

    rig.clock.advance(14_000);
    rig.server
        .json("POST", "/chat/media/restore", answer(10_000));
    rig.call("chat.media_restore", Value::Null).await;
    let back = storage(&rig, "the undo", |s| s["undo_count"] == 0).await;
    assert_eq!(ids(&back), [file(1), file(2), file(3), file(4)]);
    assert_eq!(back["used"], 10_000);
    assert_eq!(back["undo_until"], Value::Null);
    let restored = &rig.server.calls_to("POST", "/chat/media/restore")[0].body;
    assert_eq!(restored["ids"], json!([file(1), file(3)]));

    rig.server.json("POST", "/chat/media/delete", answer(8_000));
    rig.call("chat.media_delete", json!({"ids": [file(2)]}))
        .await;
    storage(&rig, "the second undo bar", |s| s["undo_count"] == 1).await;
    rig.clock.pass_all("the undo window", WINDOW_MS, 2).await;
    let gone = storage(&rig, "the delete is final", |s| s["undo_count"] == 0).await;
    assert_eq!(ids(&gone), [file(1), file(3), file(4)]);
    let late = rig.app.dispatch("chat.media_restore", Value::Null).await;
    assert_eq!(late.unwrap_err().code, "expired");
    assert_eq!(rig.server.calls_to("POST", "/chat/media/restore").len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cache_size_and_clear_work_before_login_without_opening_storage_or_network() {
    let first = file(10);
    let second = file(11);
    let rig = Rig::primed(move |root| {
        let dir = root.join("chat").join("media");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!("{}.image", first.simple())),
            vec![1u8; 1_234],
        )
        .unwrap();
        std::fs::write(
            dir.join(format!("{}.thumb", first.simple())),
            vec![2u8; 567],
        )
        .unwrap();
        std::fs::write(
            dir.join(format!("{}.image.leftover.tmp", second.simple())),
            vec![3u8; 999],
        )
        .unwrap();
    })
    .await;

    assert!(rig.app.typescript().contains("\"chat.cache_size\""));

    let size = rig.call("chat.cache_size", Value::Null).await;
    assert_eq!(size, json!(1_801));

    let view: Value = rig.slice("chat.storage").unwrap();
    assert_eq!(view["open"], false);
    assert_eq!(view["cache_bytes"], 1_801);
    assert!(rig.server.calls_to("GET", "/chat/media/usage").is_empty());
    assert!(rig.server.calls_to("GET", "/chat/media/mine").is_empty());

    let freed = rig.call("chat.cache_clear", Value::Null).await;
    assert_eq!(freed, json!(1_801));

    let media_dir = rig.root().join("chat").join("media");
    assert!(!media_dir.join(format!("{}.image", first.simple())).exists());
    assert!(!media_dir.join(format!("{}.thumb", first.simple())).exists());

    let after = rig.call("chat.cache_size", Value::Null).await;
    assert_eq!(after, json!(0));
    let view: Value = rig.slice("chat.storage").unwrap();
    assert_eq!(view["open"], false);
    assert_eq!(view["cache_bytes"], 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn storage_open_populates_local_cache_bytes_while_usage_stalls() {
    let first = file(20);
    let rig = Rig::primed(move |root| {
        let dir = root.join("chat").join("media");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!("{}.image", first.simple())),
            vec![9u8; 2_048],
        )
        .unwrap();
    })
    .await;
    rig.seed(peer_seed());
    rig.go().await;
    rig.server
        .on("GET", "/chat/media/usage", Step::Stall(Box::new(|| {})));

    let app = rig.app.clone();
    let pending = tokio::spawn(async move { app.dispatch("chat.storage_open", json!({})).await });
    let shelf = storage(&rig, "cache bytes populated while usage stalls", |s| {
        s["open"] == true && s["cache_bytes"] == 2_048
    })
    .await;
    assert_eq!(shelf["cache_bytes"], 2_048);
    assert!(!pending.is_finished());

    pending.abort();
    let _ = pending.await;
    rig.call("chat.storage_close", Value::Null).await;
}
