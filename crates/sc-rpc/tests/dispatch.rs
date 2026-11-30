use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use sc_rpc::{Router, RpcError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;

#[derive(Clone, Default)]
struct State {
    total: Arc<AtomicU64>,
}

#[derive(Deserialize, TS)]
struct Add {
    by: u64,
}

#[derive(Serialize, TS)]
struct Total {
    total: u64,
}

async fn add(state: State, args: Add) -> Result<Total, RpcError> {
    let total = state.total.fetch_add(args.by, Ordering::SeqCst) + args.by;
    Ok(Total { total })
}

async fn total(state: State, _: ()) -> Result<u64, RpcError> {
    Ok(state.total.load(Ordering::SeqCst))
}

async fn fail(_: State, _: ()) -> Result<(), RpcError> {
    Err(RpcError::new("busy", "try later"))
}

fn router() -> Router<State> {
    let mut router = Router::new();
    router
        .method("counter.add", add)
        .method("counter.total", total)
        .method("counter.fail", fail);
    router
}

#[tokio::test]
async fn dispatch_ok() {
    let router = router();
    let state = State::default();
    let out = router
        .dispatch(state.clone(), "counter.add", json!({ "by": 3 }))
        .await
        .unwrap();
    assert_eq!(out, json!({ "total": 3 }));
    let out = router
        .dispatch(state, "counter.total", Value::Null)
        .await
        .unwrap();
    assert_eq!(out, json!(3));
}

#[tokio::test]
async fn unknown_method() {
    let error = router()
        .dispatch(State::default(), "counter.nope", Value::Null)
        .await
        .unwrap_err();
    assert_eq!(error.code, RpcError::UNKNOWN_METHOD);
}

#[tokio::test]
async fn bad_args() {
    let router = router();
    for args in [json!({ "by": "three" }), json!({}), Value::Null] {
        let error = router
            .dispatch(State::default(), "counter.add", args)
            .await
            .unwrap_err();
        assert_eq!(error.code, RpcError::BAD_ARGS);
    }
}

#[tokio::test]
async fn handler_error_passes_through() {
    let error = router()
        .dispatch(State::default(), "counter.fail", Value::Null)
        .await
        .unwrap_err();
    assert_eq!(error, RpcError::new("busy", "try later"));
    assert_eq!(
        serde_json::to_value(&error).unwrap(),
        json!({ "code": "busy", "message": "try later" })
    );
}

#[test]
#[should_panic(expected = "registered twice")]
fn duplicate_method_panics() {
    let mut router = router();
    router.method("counter.add", add);
}

#[test]
#[should_panic(expected = "bad method name")]
fn bad_method_name_panics() {
    Router::<State>::new().method("add", add);
}
