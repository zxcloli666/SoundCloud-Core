use sc_rpc::{Raw, Router, RpcError};
use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;

#[derive(Serialize, TS)]
struct Stored {
    len: usize,
    name: Option<String>,
    seen: Vec<String>,
}

async fn store(_: (), raw: Raw) -> Result<Stored, RpcError> {
    Ok(Stored {
        len: raw.body.len(),
        name: raw.header("x-file-name").map(str::to_owned),
        seen: raw.headers.iter().map(|(key, _)| key.clone()).collect(),
    })
}

async fn ping(_: (), _: ()) -> Result<(), RpcError> {
    Ok(())
}

fn router() -> Router<()> {
    let mut router = Router::new();
    router
        .method("app.ping", ping)
        .method_bytes("files.store", 8, &["x-file-name", "x-file-kind"], store)
        .method_bytes("files.drop", 4, &[], store);
    router
}

fn raw(body: &[u8], headers: &[(&str, &str)]) -> Raw {
    Raw {
        body: body.to_vec().into(),
        headers: headers
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect(),
    }
}

#[tokio::test]
async fn a_bytes_method_gets_the_body_and_only_its_named_headers() {
    let out = router()
        .dispatch_bytes(
            (),
            "files.store",
            raw(
                b"12345678",
                &[("X-File-Name", "a.png"), ("cookie", "secret")],
            ),
        )
        .await
        .unwrap();
    assert_eq!(
        out,
        json!({ "len": 8, "name": "a.png", "seen": ["X-File-Name"] })
    );
}

#[tokio::test]
async fn a_body_over_the_limit_never_reaches_the_method() {
    let error = router()
        .dispatch_bytes((), "files.store", raw(b"123456789", &[]))
        .await
        .unwrap_err();
    assert_eq!(error.code, RpcError::TOO_LARGE);
}

#[tokio::test]
async fn bytes_and_json_methods_do_not_cross() {
    let router = router();
    assert_eq!(router.bytes_limit("files.store"), Some(8));
    assert_eq!(router.bytes_limit("app.ping"), None);
    assert!(!router.has_method("files.store"));
    assert!(router.knows("files.store") && router.knows("app.ping"));
    let json = router
        .dispatch((), "files.store", Value::Null)
        .await
        .unwrap_err();
    assert_eq!(json.code, RpcError::UNKNOWN_METHOD);
    let bytes = router
        .dispatch_bytes((), "app.ping", Raw::default())
        .await
        .unwrap_err();
    assert_eq!(bytes.code, RpcError::UNKNOWN_METHOD);
}

#[test]
fn the_typescript_lists_bytes_methods_with_their_headers() {
    let ts = router().typescript();
    assert!(
        ts.contains(
            "export type BytesMethods = {\n  \"files.drop\": { body: Blob | ArrayBuffer, headers: Record<string, never>, out: Stored };\n  \"files.store\": { body: Blob | ArrayBuffer, headers: { \"x-file-name\": string, \"x-file-kind\": string }, out: Stored };\n};"
        ),
        "{ts}"
    );
    assert!(!ts.contains("\"files.store\": { args"), "{ts}");
}

#[test]
#[should_panic(expected = "method app.ping registered twice")]
fn a_bytes_method_cannot_take_a_json_name() {
    router().method_bytes("app.ping", 1, &[], store);
}

#[test]
#[should_panic(expected = "method files.store registered twice")]
fn a_json_method_cannot_take_a_bytes_name() {
    router().method("files.store", ping);
}

#[test]
#[should_panic(expected = "bad header name")]
fn header_names_are_lowercase_tokens() {
    Router::<()>::new().method_bytes("files.put", 1, &["X-Name"], store);
}
