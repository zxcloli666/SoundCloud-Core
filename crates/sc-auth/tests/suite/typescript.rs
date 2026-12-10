use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Server, app_builder, endpoints, net};
use sc_store::Store;

#[tokio::test]
async fn api_and_auth_export_their_types_together() {
    let dir = tempfile::tempdir().unwrap();
    let closed = Server::closed().await;
    let api = Api::new(net(dir.path()), endpoints(&closed, &closed, &closed));
    let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(20));
    let mut builder = app_builder(dir.path());
    sc_api::register(&mut builder, &store, &api).unwrap();
    sc_auth::register(&mut builder, &store, &api).unwrap();
    let app = builder.build();

    let typescript = app.typescript();

    for name in [
        "AuthSession",
        "RecoveryView",
        "Hosts",
        "HostVerdict",
        "Refusal",
    ] {
        assert!(typescript.contains(name), "{name} is missing");
    }
    assert!(typescript.contains("\"auth.session\""));
    assert!(typescript.contains("\"api.hosts\""));
    assert!(typescript.contains("\"api.refused\""));
    assert!(!typescript.contains("token: string, premium"));
}
