use std::time::Duration;

use sc_auth::AuthChange;
use serde_json::json;
use tokio::sync::broadcast;

use crate::audio::MIN_AUDIO_SIZE;
use crate::meta::PlaybackQuality;
use crate::prefs::Prefs;
use crate::register::watch_premium;
use crate::testing::{FakeTranscoder, Server};
use crate::types::TranscoderState;
use crate::wired_support::{URN, route, until, wire};

#[tokio::test]
async fn the_cache_being_off_purges_played_tracks_at_startup_but_not_the_playing_one() {
    let prefs = Prefs {
        audio_limit_mb: -1,
        ..Prefs::default()
    };
    let wired = wire(None, prefs, None, |roots| {
        for id in 1..=2 {
            let path = roots.audio.join(format!("soundcloud_tracks_{id}.audio"));
            std::fs::write(path, vec![0u8; MIN_AUDIO_SIZE as usize]).unwrap();
        }
    });
    until("the first pass", || {
        (1..=2).all(|id| {
            !wired
                .cache
                .file_path(&format!("soundcloud:tracks:{id}"))
                .exists()
        })
    })
    .await;
    drop(wired.playing);
}

#[tokio::test]
async fn a_limit_change_settles_and_then_trims() {
    let wired = wire(None, Prefs::default(), None, |_| {});
    let cache = &wired.cache;
    let big = vec![0u8; 1024 * 1024 + 10];
    for id in 1..=3 {
        std::fs::write(cache.file_path(&format!("soundcloud:tracks:{id}")), &big).unwrap();
    }
    wired.prefs.send_modify(|prefs| prefs.audio_limit_mb = 2);
    until("the trim", || {
        (1..=3)
            .filter(|id| cache.file_path(&format!("soundcloud:tracks:{id}")).exists())
            .count()
            == 1
    })
    .await;
}

#[tokio::test]
async fn a_window_that_comes_back_runs_a_maintenance_pass() {
    let prefs = Prefs {
        audio_limit_mb: 2,
        ..Prefs::default()
    };
    let big = vec![0u8; 1024 * 1024 + 10];
    let wired = wire(None, prefs, None, |roots| {
        for id in 1..=3 {
            let path = roots.audio.join(format!("soundcloud_tracks_{id}.audio"));
            std::fs::write(path, &big).unwrap();
        }
    });
    let cache = &wired.cache;
    let kept = |ids: std::ops::RangeInclusive<u32>| {
        ids.filter(|id| cache.file_path(&format!("soundcloud:tracks:{id}")).exists())
            .count()
    };
    until("the startup trim", || kept(1..=3) == 1).await;
    for id in 4..=5 {
        std::fs::write(cache.file_path(&format!("soundcloud:tracks:{id}")), &big).unwrap();
    }
    wired.app.set_surface("main", false);
    wired.app.set_surface("main", true);
    until("the trim after the window came back", || kept(1..=5) == 1).await;
}

#[tokio::test]
async fn hidden_surface_sleeps_maintenance_while_offline_writes_keep_working() {
    let server = Server::start(route).await;
    let prefs = Prefs {
        audio_limit_mb: 2,
        ..Prefs::default()
    };
    let wired = wire(Some(&server), prefs, None, |_| {});
    let cache = &wired.cache;
    wired.app.set_surface("main", false);
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(!wired.app.drawing());

    let entry = wired
        .app
        .dispatch("cache.save_offline", json!({"urn": URN, "refetch": false}))
        .await
        .unwrap();
    assert_eq!(entry["pinned"], true);
    assert!(cache.is_cached(URN));
    assert!(cache.is_pinned(URN));

    let big = vec![0u8; 1024 * 1024 + 10];
    for id in 10..=12 {
        std::fs::write(cache.file_path(&format!("soundcloud:tracks:{id}")), &big).unwrap();
    }
    wired.prefs.send_modify(|prefs| prefs.audio_limit_mb = 2);
    tokio::time::sleep(Duration::from_millis(400)).await;
    let remaining = || {
        (10..=12)
            .filter(|id| cache.file_path(&format!("soundcloud:tracks:{id}")).exists())
            .count()
    };
    assert_eq!(remaining(), 3);

    wired.app.set_surface("main", true);
    until("maintenance catches up on show", || remaining() == 1).await;
    assert!(cache.is_pinned(URN));
}

#[tokio::test]
async fn a_premium_change_forgets_the_refusal() {
    let wired = wire(None, Prefs::default(), None, |_| {});
    let cache = wired.cache.clone();
    let (changes, receiver) = broadcast::channel(4);
    tokio::spawn(watch_premium(cache.clone(), receiver));
    cache.note_refused(PlaybackQuality::Hq, Some("s1"), Duration::from_secs(60));
    assert_eq!(
        cache.allowed_quality(PlaybackQuality::Hq, Some("s1")),
        PlaybackQuality::Sq
    );

    changes.send(AuthChange::SignedIn).unwrap();
    changes.send(AuthChange::Premium(true)).unwrap();

    until("the refusal to go", || {
        cache.allowed_quality(PlaybackQuality::Hq, Some("s1")) == PlaybackQuality::Hq
    })
    .await;
}

#[tokio::test]
async fn a_transcoder_that_turns_ready_after_startup_recovers_the_raw_files() {
    let transcoder = FakeTranscoder::in_state(TranscoderState::Preparing);
    let wired = wire(None, Prefs::default(), Some(transcoder.clone()), |roots| {
        let raw = roots.incoming.join("soundcloud_tracks_5.audio");
        std::fs::write(raw, vec![0u8; MIN_AUDIO_SIZE as usize]).unwrap();
    });
    let cache = &wired.cache;
    assert!(cache.resolve_clean_path("soundcloud:tracks:5").is_none());

    transcoder.set_state(TranscoderState::Ready);

    until("the clean file", || {
        cache.resolve_clean_path("soundcloud:tracks:5").is_some()
    })
    .await;
}
