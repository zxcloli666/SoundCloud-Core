use crate::common;

use sc_api::testing::Reply;
use sc_library::{Library, LinkFailure, LinkOutcome};
use serde_json::json;

use common::{Script, get, rig_with, timing};

#[tokio::test]
async fn resolve_link_classifies_outcomes_and_state_exposes_link() {
    let script = Script::default()
        .on(
            "/resolve?url=https%3A%2F%2Fsoundcloud.com%2Fa%2Fb",
            [Reply::json(200, r#"{"urn":"soundcloud:tracks:77"}"#)],
        )
        .on(
            "/resolve?url=https%3A%2F%2Fsoundcloud.com%2Fa%2Fgone",
            [Reply::json(404, "{}")],
        )
        .on(
            "/resolve?url=https%3A%2F%2Fsoundcloud.com%2Fa%2Fdown",
            [Reply::json(503, "{}")],
        );
    let rig = rig_with(script, timing(), |_| {}).await;
    rig.sign_in().await;
    rig.call(
        "library.type",
        json!({ "box": "search", "text": "https://soundcloud.com/a/b", "now": true }),
    )
    .await;
    assert_eq!(
        get(&rig.app, "library.search").unwrap()["link"],
        json!({ "kind": "url", "url": "https://soundcloud.com/a/b" })
    );
    let lib = rig.app.state::<Library>();
    assert_eq!(
        lib.resolve_link("https://soundcloud.com/a/b").await,
        LinkOutcome::Resolved {
            urn: "soundcloud:tracks:77".into(),
            route: "/track/soundcloud%3Atracks%3A77".into(),
        }
    );
    assert_eq!(
        lib.resolve_link("https://soundcloud.com/a/gone").await,
        LinkOutcome::Failed {
            failure: LinkFailure::NotFound
        }
    );
    assert_eq!(
        lib.resolve_link("https://soundcloud.com/a/down").await,
        LinkOutcome::Failed {
            failure: LinkFailure::Unreachable
        }
    );
}
