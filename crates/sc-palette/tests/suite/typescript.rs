use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Server, app_builder, endpoints, net};
use sc_palette::Deps;
use sc_store::Store;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn typescript_exports_palette_slice_methods_and_types() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let status = Server::closed().await;
    let net = net(root);
    let api = Api::new(net.clone(), endpoints(&status, &status, &status));
    let store = Store::new(root.join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(20));
    let mut builder = app_builder(root);
    sc_settings::register(&mut builder, &store, None).unwrap();
    let player =
        sc_player::register(&mut builder, &store, &api, sc_player::Timing::default()).unwrap();
    sc_palette::register(&mut builder, Deps { net, player });
    let app = builder.build();
    let ts = app.typescript();

    for name in [
        "palette.current",
        "palette.cover",
        "palette.scene",
        "CurrentPalette",
        "CoverPalette",
        "ScenePalette",
        "PaletteUrl",
        "cover_url",
        "scene_url",
        "tint_primary",
        "tint_secondary",
    ] {
        assert!(ts.contains(name), "{name} is missing from:\n{ts}");
    }
}
