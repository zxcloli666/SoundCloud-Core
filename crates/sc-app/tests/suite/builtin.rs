use crate::common;

use std::sync::Arc;

use sc_app::AppInfo;
use sc_rpc::RpcError;
use serde_json::{Value, json};

#[tokio::test]
async fn app_info() {
    let app = common::builder(&Arc::default()).build();
    let info: AppInfo =
        serde_json::from_value(app.dispatch("app.info", Value::Null).await.unwrap()).unwrap();
    assert_eq!(info.version, "1.2.3");
    assert_eq!(info.os, std::env::consts::OS);
    assert_eq!(info.arch, std::env::consts::ARCH);
}

#[tokio::test]
async fn window_methods_reach_the_port() {
    let calls = Arc::default();
    let app = common::builder(&calls).build();
    for method in [
        "window.minimize",
        "window.toggle_maximize",
        "window.start_drag",
    ] {
        assert_eq!(
            app.dispatch(method, Value::Null).await.unwrap(),
            Value::Null
        );
    }
    app.dispatch("window.set_fullscreen", json!({ "fullscreen": true }))
        .await
        .unwrap();
    assert_eq!(
        app.dispatch("window.is_fullscreen", Value::Null)
            .await
            .unwrap(),
        json!(true)
    );
    assert_eq!(
        calls.taken(),
        [
            "minimize",
            "toggle_maximize",
            "start_drag",
            "set_fullscreen true"
        ]
    );
}

#[tokio::test]
async fn port_error_is_an_rpc_error() {
    let app = common::builder(&Arc::default()).build();
    let error = app.dispatch("window.close", Value::Null).await.unwrap_err();
    assert_eq!(error, RpcError::new("port", "window is gone"));
}

#[tokio::test]
async fn opener_opens_only_web_and_contact_links() {
    let calls = Arc::default();
    let app = common::builder(&calls).build();
    for url in ["https://soundcloud.com", "mailto:a@b.c", "tel:+100"] {
        app.dispatch("opener.open_url", json!({ "url": url }))
            .await
            .unwrap();
    }
    for url in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "soundcloud.com",
        "https:",
        "mailto:",
        "x-apple.systempreferences:com.apple.preference.security",
        "ms-settings:privacy-microphone",
        "sc://track/1",
    ] {
        let error = app
            .dispatch("opener.open_url", json!({ "url": url }))
            .await
            .unwrap_err();
        assert_eq!(error.code, "bad_url");
    }
    assert_eq!(
        calls.taken(),
        [
            "open_url https://soundcloud.com",
            "open_url mailto:a@b.c",
            "open_url tel:+100",
        ]
    );
}

#[tokio::test]
async fn unknown_method_and_bad_args() {
    let app = common::builder(&Arc::default()).build();
    let error = app.dispatch("app.nope", Value::Null).await.unwrap_err();
    assert_eq!(error.code, RpcError::UNKNOWN_METHOD);
    let error = app
        .dispatch("window.set_fullscreen", json!({ "fullscreen": "yes" }))
        .await
        .unwrap_err();
    assert_eq!(error.code, RpcError::BAD_ARGS);
}
