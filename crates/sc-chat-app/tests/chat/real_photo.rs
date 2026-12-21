use bytes::Bytes;
use sc_app::{App, Body, Request};
use sc_rpc::Raw;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::real::{LIMIT, read};
use crate::support::{png, until};

fn photo(app: &App, conv: Uuid) -> Option<Value> {
    let thread = read(app, &format!("chat_thread:{conv}"))?;
    thread["rows"]
        .as_array()?
        .iter()
        .filter_map(|row| row.as_str()?.strip_prefix("msg:"))
        .filter_map(|id| read(app, &format!("chat_msg:{conv}:{id}")))
        .find(|msg| msg["mine"] == true && msg["seq"].is_number() && msg["media"][0].is_string())
}

async fn fetch(app: &App, path: String) -> (u16, Vec<u8>) {
    let answer = app
        .serve(
            "chatmedia",
            Request {
                path,
                ..Request::default()
            },
        )
        .await;
    let bytes = match answer.body {
        Body::Bytes(bytes) => bytes.to_vec(),
        Body::Stream(_) => Vec::new(),
    };
    (answer.status, bytes)
}

fn stored(storage: &Value, id: &Value) -> bool {
    storage["items"]
        .as_array()
        .is_some_and(|items| items.iter().any(|item| item["id"] == *id))
}

async fn shelf(app: &App, what: &str, done: impl Fn(&Value) -> bool) -> Value {
    until(app, "chat.storage", what, LIMIT, done).await
}

pub async fn photo_round_trip(app: &App, conv: Uuid) {
    until(
        app,
        "chat.config",
        "STAR in the config",
        LIMIT,
        |config: &Value| config["media"]["star"] == true,
    )
    .await;
    let raw = Raw {
        body: Bytes::from(png()),
        headers: vec![
            ("x-chat-conv".into(), conv.to_string()),
            ("x-chat-name".into(), "real.png".into()),
        ],
    };
    let attached = app.dispatch_bytes("chat.attach_data", raw).await.unwrap();
    let upload = attached["added"][0].as_str().unwrap().to_owned();
    let key = format!("chat_upload:{upload}");
    until(app, &key, "the upload", LIMIT, |view: &Value| {
        view["state"] == "uploaded"
    })
    .await;
    let (status, local) = fetch(app, format!("{upload}/upload-image")).await;
    assert_eq!(status, 200);

    app.dispatch("chat.compose_send", json!({"conv": conv}))
        .await
        .unwrap();
    let thread = format!("chat_thread:{conv}");
    until(app, &thread, "the photo ack", LIMIT, |_: &Value| {
        photo(app, conv).is_some()
    })
    .await;
    let media = photo(app, conv).unwrap()["media"][0].clone();
    app.dispatch("chat.cache_clear", Value::Null).await.unwrap();
    let (status, fetched) = fetch(app, format!("{}/image", media.as_str().unwrap())).await;
    assert_eq!(status, 200);
    assert_eq!(fetched, local);

    app.dispatch("chat.storage_open", json!({"conv": conv}))
        .await
        .unwrap();
    shelf(app, "the photo in storage", |s| stored(s, &media)).await;
    app.dispatch("chat.storage_delete", json!({"ids": [media]}))
        .await
        .unwrap();
    shelf(app, "the undo bar", |s| {
        s["undo_count"] == 1 && !stored(s, &media)
    })
    .await;
    app.dispatch("chat.media_restore", Value::Null)
        .await
        .unwrap();
    shelf(app, "the photo is back", |s| {
        s["undo_count"] == 0 && stored(s, &media)
    })
    .await;

    app.dispatch("chat.media_delete", json!({"ids": [media]}))
        .await
        .unwrap();
    shelf(app, "the second undo bar", |s| s["undo_count"] == 1).await;
    shelf(app, "the delete is final", |s| {
        s["undo_count"] == 0 && !stored(s, &media)
    })
    .await;
    let late = app.dispatch("chat.media_restore", Value::Null).await;
    assert_eq!(late.unwrap_err().code, "expired");
    app.dispatch("chat.storage_close", Value::Null)
        .await
        .unwrap();
}
