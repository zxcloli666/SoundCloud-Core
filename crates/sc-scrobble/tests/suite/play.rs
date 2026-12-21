use crate::common;

use std::time::Duration;

use common::{Server, config, rig_in, until};
use sc_scrobble::{Playback, PlayedTrack, Scrobbler};
use serde_json::json;

fn track() -> PlayedTrack {
    PlayedTrack {
        urn: "soundcloud:tracks:1".into(),
        artist: "Artist".into(),
        title: "Song".into(),
        duration_secs: 40.0,
        url: None,
    }
}

fn at(position: f64) -> Playback {
    Playback {
        position,
        playing: true,
        duration: 40.0,
    }
}

fn listen_to_the_end(scrobbler: &Scrobbler) {
    scrobbler.track_started(track(), at(0.0));
    for second in 1..=25 {
        scrobbler.playback(at(f64::from(second)));
    }
}

async fn listenbrainz_rig(
    dir: &std::path::Path,
    lb: &Server,
    fm: &Server,
    with_settings: bool,
) -> common::Rig {
    let rig = rig_in(dir, config(fm, lb), |builder| {
        if with_settings {
            let store = sc_store::Store::new(dir, tokio::runtime::Handle::current())
                .with_throttle(Duration::from_millis(10));
            sc_settings::register(builder, &store, None).unwrap();
        }
    });
    rig.scrobbler
        .connect_listenbrainz_token("tkn")
        .await
        .unwrap();
    rig
}

fn lb_server() -> impl Fn(&common::Seen) -> (u16, String) {
    |seen| {
        if seen.path.ends_with("/validate-token") {
            (200, r#"{"valid":true,"user_name":"u"}"#.to_owned())
        } else {
            (200, r#"{"status":"ok"}"#.to_owned())
        }
    }
}

#[tokio::test]
async fn a_played_track_reaches_the_service() {
    let fm = Server::start(|_| (200, "{}".to_owned())).await;
    let lb = Server::start(lb_server()).await;
    let dir = tempfile::tempdir().unwrap();
    let rig = listenbrainz_rig(dir.path(), &lb, &fm, false).await;

    listen_to_the_end(&rig.scrobbler);

    until("single listen", || {
        lb.calls("\"listen_type\":\"single\"").len() == 1
    })
    .await;
    assert_eq!(lb.calls("\"listen_type\":\"playing_now\"").len(), 1);
    let snapshot = rig.app.snapshot(&["scrobble.live".to_owned()]);
    let live = &snapshot.slices[0].value;
    assert_eq!(live["phase"], "scrobbled");
    assert_eq!(live["sent"], 1);
    assert_eq!(live["threshold"], 20);
}

#[tokio::test]
async fn the_settings_slice_switches_scrobbling_and_now_playing() {
    let fm = Server::start(|_| (200, "{}".to_owned())).await;
    let lb = Server::start(lb_server()).await;
    let dir = tempfile::tempdir().unwrap();
    let rig = listenbrainz_rig(dir.path(), &lb, &fm, true).await;

    rig.app
        .dispatch("settings.patch", json!({ "scrobble_now_playing": false }))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    listen_to_the_end(&rig.scrobbler);
    until("single listen", || {
        lb.calls("\"listen_type\":\"single\"").len() == 1
    })
    .await;
    assert!(lb.calls("playing_now").is_empty());

    rig.app
        .dispatch("settings.patch", json!({ "scrobble_enabled": false }))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    listen_to_the_end(&rig.scrobbler);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(lb.calls("\"listen_type\":\"single\"").len(), 1);
}

#[tokio::test]
async fn disconnecting_stops_counting_the_current_track() {
    let fm = Server::start(|_| (200, "{}".to_owned())).await;
    let lb = Server::start(lb_server()).await;
    let dir = tempfile::tempdir().unwrap();
    let rig = listenbrainz_rig(dir.path(), &lb, &fm, false).await;
    rig.scrobbler.track_started(track(), at(0.0));
    for second in 1..=5 {
        rig.scrobbler.playback(at(f64::from(second)));
    }
    rig.scrobbler
        .disconnect(sc_scrobble::Service::Listenbrainz)
        .await;
    for second in 6..=30 {
        rig.scrobbler.playback(at(f64::from(second)));
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        lb.calls("submit-listens")
            .iter()
            .all(|seen| seen.body.contains("playing_now"))
    );
    let snapshot = rig.app.snapshot(&["scrobble.live".to_owned()]);
    assert_eq!(snapshot.slices[0].value["phase"], "idle");
}
