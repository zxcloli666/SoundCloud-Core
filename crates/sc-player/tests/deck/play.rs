use std::time::Duration;

use serde_json::json;
use tokio::time::Instant;

use std::sync::{Arc, Mutex};

use crate::rig::{Rig, rig, shelf, track, until, urn};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_track_loads_plays_and_moves_on_at_its_natural_end() {
    let rig = rig(shelf(&[(1, 5.5), (2, 3.0)])).await;
    rig.sign_in().await;
    let trace = trace(&rig);
    rig.play(&[track(1, 5.5), track(2, 3.0)]);

    until("track 1 plays", || rig.playing_file(1)).await;
    assert_eq!(rig.slice("player.now")["quality"], "hq");
    assert_eq!(rig.slice("player.now")["source"], "api");
    until("the clock runs", || {
        rig.slice("player.clock")["playing"] == true
    })
    .await;
    until("track 1 cached", || rig.cache.is_cached(&urn(1))).await;
    assert_eq!(
        rig.player.playing().borrow().as_deref(),
        Some(urn(1).as_str())
    );

    until("track 2 starts at the end of track 1", || {
        rig.current() == Some(2)
    })
    .await;
    until("track 2 plays", || rig.playing_file(2)).await;
    assert_eq!(
        rig.player.playing().borrow().as_deref(),
        Some(urn(2).as_str())
    );

    until("two history rows", || {
        rig.server.bodies("POST", "/history").len() == 2
    })
    .await;
    let rows = rig.server.bodies("POST", "/history");
    assert_eq!(rows[0]["scTrackId"], urn(1));
    assert_eq!(rows[0]["title"], "track 1");
    assert_eq!(rows[0]["artistName"], "artist");
    assert_eq!(rows[0]["duration"], 5500);
    until("the listened time of track 1", || {
        !rig.server.bodies("POST", "/history/h1/listened").is_empty()
    })
    .await;
    let listened = rig.server.bodies("POST", "/history/h1/listened");
    let ms = listened[0]["listenedMs"].as_u64().unwrap();
    assert!(
        (5000..=5800).contains(&ms),
        "listened {ms} ms of 5500, trace {:?}",
        trace.lock().unwrap()
    );

    until("a full play of track 1", || {
        !rig.events("full_play").is_empty()
    })
    .await;
    let full = &rig.events("full_play")[0];
    assert_eq!(full["scTrackId"], urn(1));
    assert_eq!(full["scUserId"], "soundcloud:users:7");
    assert!(rig.events("skip").is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_seek_moves_the_engine_and_reports_one_seek_event() {
    let rig = rig(shelf(&[(1, 8.0)])).await;
    rig.sign_in().await;
    rig.play(&[track(1, 8.0)]);
    until("track 1 plays", || rig.playing_file(1)).await;

    rig.player.seek(4.0);
    rig.player.seek(5.0);
    until("the engine is past 5 s", || rig.engine.position() >= 5.0).await;
    assert!(rig.player.position() >= 5.0);
    until("the seek event", || !rig.events("seek").is_empty()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let seeks = rig.events("seek");
    assert_eq!(seeks.len(), 1);
    assert_eq!(seeks[0]["scTrackId"], urn(1));
    assert_eq!(seeks[0]["positionMs"], 5000);
    assert_eq!(seeks[0]["source"], "player");
    assert!(seeks[0]["fromMs"].as_u64().unwrap() < 2000);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn crossfade_starts_the_next_track_before_the_end() {
    let rig = rig(shelf(&[(1, 7.0), (2, 3.0)])).await;
    rig.sign_in().await;
    rig.settings(json!({ "crossfade_sec": 1 })).await;
    rig.play(&[track(1, 7.0), track(2, 3.0)]);

    until("track 1 plays", || rig.playing_file(1)).await;
    let mut heard = 0.0_f64;
    until("track 2 starts", || {
        if rig.current() == Some(2) {
            return true;
        }
        heard = heard.max(rig.engine.position());
        false
    })
    .await;
    assert!(
        (5.0..6.5).contains(&heard),
        "switched at {heard:.2} s of track 1"
    );
    assert!(rig.cache.is_cached(&urn(2)));
    until("track 2 plays", || rig.playing_file(2)).await;
    until("a full play of track 1", || {
        !rig.events("full_play").is_empty()
    })
    .await;
    assert_eq!(rig.events("full_play")[0]["positionPct"], 1.0);
    assert!(rig.events("skip").is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_skip_before_thirty_seconds_is_a_skip_event() {
    let rig = rig(shelf(&[(1, 10.0), (2, 3.0)])).await;
    rig.sign_in().await;
    rig.play(&[track(1, 10.0), track(2, 3.0)]);
    until("track 1 plays", || rig.playing_file(1)).await;
    tokio::time::sleep(Duration::from_millis(500)).await;

    rig.player.next();
    until("track 2 plays", || rig.playing_file(2)).await;
    until("the skip event", || !rig.events("skip").is_empty()).await;
    let skip = &rig.events("skip")[0];
    assert_eq!(skip["scTrackId"], urn(1));
    assert!(skip["positionPct"].as_f64().unwrap() < 0.2);
    assert!(rig.events("full_play").is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_started_track_is_announced_to_listenbrainz() {
    let rig = rig(shelf(&[(1, 6.0)])).await;
    rig.scrobbler
        .connect_listenbrainz_token("tkn")
        .await
        .unwrap();
    let mut long = track(1, 6.0);
    long.duration = 60_000;
    rig.play(&[long]);

    until("now playing is sent", || {
        rig.server
            .hits("POST", "/1/submit-listens")
            .iter()
            .any(|hit| hit.body.contains("\"listen_type\":\"playing_now\""))
    })
    .await;
    assert_eq!(rig.slice("scrobble.live")["phase"], "listening");
}

type Trace = Arc<Mutex<Vec<(u64, f64, bool, f64)>>>;

fn trace(rig: &Rig) -> Trace {
    let trace = Trace::default();
    let engine = rig.engine.clone();
    let store = rig.app.store().clone();
    let samples = Arc::downgrade(&trace);
    tokio::spawn(async move {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(4) {
            let Some(samples) = samples.upgrade() else {
                return;
            };
            let clock = store.snapshot(&["player.clock".to_string()]);
            let pos = clock
                .slices
                .first()
                .and_then(|slice| slice.value["pos"].as_f64())
                .unwrap_or(-1.0);
            samples.lock().unwrap().push((
                started.elapsed().as_millis() as u64,
                engine.position(),
                engine.is_playing(),
                pos,
            ));
            drop(samples);
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    trace
}
