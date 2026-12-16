use crate::common;

use std::time::Duration;

use common::{Latch, call_bars, rig, track, wave_json};
use sc_waveform::{BAR_FLOOR, Waveform};
use serde_json::json;
use tokio::runtime::Handle;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fetches_caches_and_reuses_raw_samples_across_bar_counts_and_urn() {
    let rig = rig().await;
    let target = "https://wave.sndcdn.com/track-1_m.json";
    let samples: Vec<f32> = (0..1800).map(|i| (i % 140) as f32).collect();
    rig.server.mount(target, 200, wave_json(&samples));

    let deck = call_bars(
        &rig.app,
        json!({ "url": "http://wave.sndcdn.com/track-1_m.png", "count": 52 }),
    )
    .await
    .unwrap();
    assert_eq!(deck.bars.len(), 52);
    assert!(
        deck.bars
            .iter()
            .all(|v| v.is_finite() && (BAR_FLOOR..=1.0).contains(v))
    );
    assert_eq!(rig.server.count(target), 1);

    let wide = call_bars(&rig.app, json!({ "url": target, "count": 120 }))
        .await
        .unwrap();
    assert_eq!(wide.bars.len(), 120);
    assert_eq!(rig.server.count(target), 1);

    rig.tracks.set(
        "soundcloud:tracks:1",
        track(1, Some("https://wave.sndcdn.com/track-1_m.png")),
    );
    let by_urn = call_bars(
        &rig.app,
        json!({ "urn": "soundcloud:tracks:1", "count": 64 }),
    )
    .await
    .unwrap();
    assert_eq!(by_urn.bars.len(), 64);

    let moment = call_bars(
        &rig.app,
        json!({
            "urn": "soundcloud:tracks:1",
            "count": 40,
            "startMs": 10_000,
            "lengthMs": 20_000,
        }),
    )
    .await
    .unwrap();
    assert_eq!(moment.bars.len(), 40);
    assert_eq!(rig.server.count(target), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_slow_requests_share_one_http_fetch() {
    let rig = rig().await;
    let target = "https://wave.sndcdn.com/slow_m.json";
    let gate = Latch::new();
    let samples: Vec<f32> = (0..400).map(|i| (i % 140) as f32).collect();
    rig.server
        .mount_gated(target, wave_json(&samples), gate.clone());

    let app1 = rig.app.clone();
    let app2 = rig.app.clone();
    let app3 = rig.app.clone();
    let app4 = rig.app.clone();
    let f1 = tokio::spawn(async move {
        call_bars(
            &app1,
            json!({ "url": "http://wave.sndcdn.com/slow_m.png", "count": 52 }),
        )
        .await
    });
    let f2 =
        tokio::spawn(async move { call_bars(&app2, json!({ "url": target, "count": 64 })).await });
    let f3 =
        tokio::spawn(async move { call_bars(&app3, json!({ "url": target, "count": 120 })).await });
    let f4 =
        tokio::spawn(async move { call_bars(&app4, json!({ "url": target, "count": 160 })).await });

    rig.server.wait_hit(target).await;
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert_eq!(rig.server.count(target), 1);
    gate.open();

    let (r1, r2, r3, r4) = tokio::join!(f1, f2, f3, f4);
    assert_eq!(r1.unwrap().unwrap().bars.len(), 52);
    assert_eq!(r2.unwrap().unwrap().bars.len(), 64);
    assert_eq!(r3.unwrap().unwrap().bars.len(), 120);
    assert_eq!(r4.unwrap().unwrap().bars.len(), 160);
    assert_eq!(rig.server.count(target), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn missing_404_empty_corrupt_and_transient_errors_return_none() {
    let rig = rig().await;

    rig.tracks.set("soundcloud:tracks:9", track(9, None));
    assert_eq!(
        call_bars(
            &rig.app,
            json!({ "urn": "soundcloud:tracks:9", "count": 52 })
        )
        .await,
        None
    );
    assert_eq!(call_bars(&rig.app, json!({ "count": 52 })).await, None);
    assert_eq!(
        call_bars(
            &rig.app,
            json!({ "url": "https://wave.sndcdn.com/x.json", "count": 0 })
        )
        .await,
        None
    );
    assert_eq!(
        call_bars(
            &rig.app,
            json!({ "url": "http://localhost/secret.json", "count": 52 })
        )
        .await,
        None
    );

    let missing = "https://wave.sndcdn.com/missing_m.json";
    assert_eq!(
        call_bars(&rig.app, json!({ "url": missing, "count": 52 })).await,
        None
    );
    assert_eq!(
        call_bars(&rig.app, json!({ "url": missing, "count": 52 })).await,
        None
    );
    assert_eq!(rig.server.count(missing), 1);

    let empty = "https://wave.sndcdn.com/empty_m.json";
    rig.server.mount(empty, 200, wave_json(&[]));
    assert_eq!(
        call_bars(&rig.app, json!({ "url": empty, "count": 52 })).await,
        None
    );
    assert_eq!(
        call_bars(&rig.app, json!({ "url": empty, "count": 52 })).await,
        None
    );
    assert_eq!(rig.server.count(empty), 1);

    let corrupt = "https://wave.sndcdn.com/corrupt_m.json";
    rig.server
        .mount_raw(corrupt, 200, b"{not valid json".to_vec());
    assert_eq!(
        call_bars(&rig.app, json!({ "url": corrupt, "count": 52 })).await,
        None
    );
    assert_eq!(rig.server.count(corrupt), 1);

    let flaky = "https://wave.sndcdn.com/flaky_m.json";
    rig.server.mount_raw(flaky, 503, b"busy".to_vec());
    assert_eq!(
        call_bars(&rig.app, json!({ "url": flaky, "count": 52 })).await,
        None
    );
    assert_eq!(rig.server.count(flaky), 1);

    rig.server.mount(flaky, 200, wave_json(&[70.0, 140.0]));
    let recovered = call_bars(&rig.app, json!({ "url": flaky, "count": 52 }))
        .await
        .unwrap();
    assert_eq!(recovered.bars.len(), 52);
    assert_eq!(rig.server.count(flaky), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cache_evicts_oldest_entry_and_expires_after_ttl() {
    let rig = rig().await;
    let wave = Waveform::with_cache(
        rig.net.clone(),
        Handle::current(),
        2,
        Duration::from_millis(80),
    );
    let a = "https://wave.sndcdn.com/a_m.json";
    let b = "https://wave.sndcdn.com/b_m.json";
    let c = "https://wave.sndcdn.com/c_m.json";
    rig.server.mount(a, 200, wave_json(&[50.0, 100.0]));
    rig.server.mount(b, 200, wave_json(&[60.0, 110.0]));
    rig.server.mount(c, 200, wave_json(&[70.0, 120.0]));

    assert!(wave.bars(a, 10).await.is_some());
    assert!(wave.bars(b, 10).await.is_some());
    assert!(wave.bars(c, 10).await.is_some());
    assert!(wave.bars(b, 10).await.is_some());
    assert_eq!(rig.server.count(b), 1);

    assert!(wave.bars(a, 10).await.is_some());
    assert_eq!(rig.server.count(a), 2);

    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(wave.bars(b, 10).await.is_some());
    assert_eq!(rig.server.count(b), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn typescript_exports_waveform_method_and_types() {
    let rig = rig().await;
    let ts = rig.app.typescript();
    for name in [
        "waveform.bars",
        "WaveformBars",
        "WaveformBarsArgs",
        "startMs",
        "lengthMs",
        "durationMs",
    ] {
        assert!(ts.contains(name), "{name} is missing from:\n{ts}");
    }
    for bad in ["start_ms", "length_ms", "duration_ms"] {
        assert!(!ts.contains(bad), "snake_case {bad} leaked into:\n{ts}");
    }
}
