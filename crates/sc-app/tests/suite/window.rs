use crate::common;

use std::sync::Arc;

use sc_app::{Scope, WINDOW_KEY, WindowState};
use sc_rpc::ServerMsg;
use serde_json::json;

#[tokio::test]
async fn the_window_starts_visible_and_takes_what_the_shell_reports() {
    let app = common::builder(&Arc::default()).build();
    let first = app.store().get(WINDOW_KEY).unwrap();
    assert_eq!(
        *first.value,
        json!({ "visible": true, "focused": false, "fullscreen": false })
    );
    let mut feed = app.feed(Scope::Main);
    feed.subscribe(vec![WINDOW_KEY.into()]);
    app.window().set(WindowState {
        visible: false,
        focused: false,
        fullscreen: true,
    });
    match feed.next().await {
        Some(ServerMsg::Slice(slice)) => assert_eq!(
            *slice.value,
            json!({ "visible": false, "focused": false, "fullscreen": true })
        ),
        other => panic!("not a slice: {other:?}"),
    }
    assert!(
        app.typescript().contains("\"window.state\": WindowState;"),
        "{}",
        app.typescript()
    );
}

#[tokio::test]
async fn a_module_reads_the_window_while_the_app_builds() {
    let builder = common::builder(&Arc::default());
    builder.window().update(|state| state.focused = true);
    let app = builder.build();
    assert!(app.window().get().focused);
    assert!(!app.allows(Scope::Shared, WINDOW_KEY));
}
