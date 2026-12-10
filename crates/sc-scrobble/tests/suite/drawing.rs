use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::{Server, config, rig_in, until};
use sc_app::Change;
use sc_scrobble::{LIVE_KEY, Playback, PlayedTrack};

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

#[tokio::test]
async fn scrobble_submits_while_not_drawing_without_live_slice_writes_and_catches_up() {
    let fm = Server::start(|_| (200, "{}".to_owned())).await;
    let lb = Server::start(|seen| {
        if seen.path.ends_with("/validate-token") {
            (200, r#"{"valid":true,"user_name":"u"}"#.to_owned())
        } else {
            (200, r#"{"status":"ok"}"#.to_owned())
        }
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let rig = rig_in(dir.path(), config(&fm, &lb), |_| {});
    rig.scrobbler
        .connect_listenbrainz_token("tkn")
        .await
        .unwrap();

    rig.app.set_surface("app", false);
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(!rig.app.drawing());

    let mut changes = rig.app.store().bus().subscribe();
    let live_writes = Arc::new(AtomicUsize::new(0));
    let count = live_writes.clone();
    let task = tokio::spawn(async move {
        while let Ok(change) = changes.recv().await {
            if let Change::Slice(slice) = change
                && slice.key.as_ref() == LIVE_KEY
            {
                count.fetch_add(1, Ordering::SeqCst);
            }
        }
    });

    rig.scrobbler.track_started(track(), at(0.0));
    for second in 1..=25 {
        rig.scrobbler.playback(at(f64::from(second)));
    }
    until("single listen submitted while hidden", || {
        lb.calls("\"listen_type\":\"single\"").len() == 1
    })
    .await;
    assert_eq!(lb.calls("\"listen_type\":\"playing_now\"").len(), 1);
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(live_writes.load(Ordering::SeqCst), 0);
    task.abort();

    rig.app.set_surface("app", true);
    until("scrobble.live catches up on show", || {
        let snap = rig.app.snapshot(&[LIVE_KEY.to_owned()]);
        snap.slices[0].value["phase"] == "scrobbled" && snap.slices[0].value["sent"] == 1
    })
    .await;
}
