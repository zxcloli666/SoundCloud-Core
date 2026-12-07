use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{app_builder, endpoints, net};
use sc_app::Change;
use sc_player::{CLOCK_KEY, Timing};
use sc_store::Store;

use crate::wav::{extrapolate, make_track, parse_clock, unix_ms_f64};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn deadband_suppresses_noise_and_recovers_without_backward_move() {
    let dir = tempfile::tempdir().unwrap();
    let net = net(dir.path());
    let base = "http://127.0.0.1:9";
    let api = Api::new(net, endpoints(base, base, base));
    let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current());
    let mut builder = app_builder(dir.path());
    let player = sc_player::register(
        &mut builder,
        &store,
        &api,
        Timing {
            resync: Duration::from_millis(80),
            ..Timing::default()
        },
    )
    .unwrap();
    let app = builder.build();
    player.play(make_track(1, 60.0), None, None);
    player.set_clock(10.0, true);
    let ver0 = app.store().get(CLOCK_KEY).unwrap().version;

    for offset in [0.008, -0.009, 0.011, -0.010, 0.005] {
        tokio::time::sleep(Duration::from_millis(100)).await;
        player.tick(player.position() + offset);
    }
    assert_eq!(app.store().get(CLOCK_KEY).unwrap().version, ver0);

    let before_drift = extrapolate(
        &parse_clock(&app.store().get(CLOCK_KEY).unwrap().value).unwrap(),
        60.0,
        unix_ms_f64(),
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    let lagged = player.position() - 0.040;
    player.tick(lagged);
    let after_clock = parse_clock(&app.store().get(CLOCK_KEY).unwrap().value).unwrap();
    assert!(after_clock.rate < 1.0);
    let after_drawn = extrapolate(&after_clock, 60.0, unix_ms_f64());
    assert!(after_drawn >= before_drift - 0.002);

    player.tick(player.position());
    let settled = parse_clock(&app.store().get(CLOCK_KEY).unwrap().value).unwrap();
    assert!((settled.rate - 1.0).abs() < 1e-6);

    app.set_surface("app", false);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let hidden_writes = Arc::new(AtomicUsize::new(0));
    let count = hidden_writes.clone();
    let mut bus = app.store().bus().subscribe();
    let watcher = tokio::spawn(async move {
        while let Ok(change) = bus.recv().await {
            if let Change::Slice(slice) = change
                && slice.key.as_ref() == CLOCK_KEY
            {
                count.fetch_add(1, Ordering::SeqCst);
            }
        }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    player.tick(player.position() + 0.06);
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert_eq!(hidden_writes.load(Ordering::SeqCst), 0);
    watcher.abort();
}
