use crate::common;

use std::sync::Arc;

use sc_app::{App, Builder, Slice};
use sc_rpc::{Raw, RpcError};
use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;

#[derive(Clone, Default, Serialize, TS)]
struct Dropped {
    name: String,
    len: usize,
}

async fn drop_file(app: App, raw: Raw) -> Result<usize, RpcError> {
    let name = raw.header("x-inbox-name").unwrap_or_default().to_owned();
    let len = raw.body.len();
    app.state::<Slice<Dropped>>().set(Dropped { name, len });
    Ok(len)
}

fn inbox(app: &mut Builder) {
    let last = app.slice("inbox.last", Dropped::default());
    app.provide(last);
    app.method_bytes("inbox.drop", 16, &["x-inbox-name"], drop_file);
}

#[tokio::test]
async fn a_bytes_method_gets_the_body_and_writes_its_slice() {
    let app = common::builder(&Arc::default()).module(inbox).build();
    assert_eq!(app.bytes_limit("inbox.drop"), Some(16));
    assert_eq!(app.bytes_limit("app.info"), None);
    let raw = Raw {
        body: vec![7u8; 16].into(),
        headers: vec![("x-inbox-name".into(), "cat.png".into())],
    };
    assert_eq!(
        app.dispatch_bytes("inbox.drop", raw).await.unwrap(),
        json!(16)
    );
    let last = app.store().get("inbox.last").unwrap();
    assert_eq!(*last.value, json!({ "name": "cat.png", "len": 16 }));
}

#[tokio::test]
async fn a_body_over_the_limit_is_refused() {
    let app = common::builder(&Arc::default()).module(inbox).build();
    let raw = Raw {
        body: vec![7u8; 17].into(),
        ..Raw::default()
    };
    let error = app.dispatch_bytes("inbox.drop", raw).await.unwrap_err();
    assert_eq!(error.code, RpcError::TOO_LARGE);
    let json = app.dispatch("inbox.drop", Value::Null).await.unwrap_err();
    assert_eq!(json.code, RpcError::UNKNOWN_METHOD);
}

#[tokio::test]
async fn the_typescript_has_the_bytes_method() {
    let app = common::builder(&Arc::default()).module(inbox).build();
    let ts = app.typescript();
    assert!(
        ts.contains("\"inbox.drop\": { body: Blob | ArrayBuffer, headers: { \"x-inbox-name\": string }, out: number };"),
        "{ts}"
    );
}
