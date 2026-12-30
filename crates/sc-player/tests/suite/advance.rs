use std::time::Duration;

use crate::common::{Rig, Script, current, ids, page, quiet, rig, settle, track, tracks};
use sc_player::{QueueContext, QueueContextKind};

async fn pending_wave() -> Rig {
    let rig = rig(Script::default()).await;
    rig.player.play(
        track(1),
        Some(tracks([1])),
        Some(QueueContext {
            kind: QueueContextKind::Wave,
            id: None,
        }),
    );
    rig.player.advance();
    tokio::task::yield_now().await;
    rig
}

#[tokio::test]
async fn pause_keeps_manual_additions_pending_until_next() {
    let rig = pending_wave().await;
    rig.player.pause();
    rig.player.add_end(tracks([2]));
    quiet(40).await;
    assert_eq!(current(&rig.player), Some(1));
    assert!(!rig.player.now().playing);
    rig.player.next();
    assert_eq!(current(&rig.player), Some(2));
    assert!(rig.player.now().playing);
}

#[tokio::test]
async fn seeking_back_keeps_late_wave_results_without_advancing() {
    let rig = pending_wave().await;
    let revision = rig.player.queue_revision();
    rig.player.seek(3.0);
    assert!(rig.player.append_wave_if_current(revision, tracks([2])));
    quiet(40).await;
    assert_eq!(ids(&rig.player.tracks()), [1, 2]);
    assert_eq!(current(&rig.player), Some(1));
    assert!(rig.player.now().playing);
}

#[tokio::test]
async fn empty_refill_cannot_stop_a_restarted_track() {
    let rig = pending_wave().await;
    rig.player.play_index(0);
    let revision = rig.player.queue_revision();
    assert!(rig.player.append_wave_if_current(revision, Vec::new()));
    quiet(40).await;
    assert_eq!(current(&rig.player), Some(1));
    assert!(rig.player.now().playing);
}

#[tokio::test]
async fn next_after_pause_starts_a_new_wait_for_the_same_track() {
    let rig = pending_wave().await;
    rig.player.toggle();
    rig.player.next();
    let revision = rig.player.queue_revision();
    assert!(rig.player.append_wave_if_current(revision, tracks([2])));
    settle("explicit next", || current(&rig.player) == Some(2)).await;
    assert!(rig.player.now().playing);
}

#[tokio::test]
async fn pause_during_playlist_fetch_keeps_the_page_and_current_track() {
    let path = "/playlists/42/tracks";
    let delayed = page([1, 2, 3], false).after(Duration::from_millis(100));
    let rig = rig(Script::default().on(path, [delayed])).await;
    rig.player.play(
        track(1),
        Some(tracks([1])),
        Some(QueueContext {
            kind: QueueContextKind::Playlist,
            id: Some("42".into()),
        }),
    );
    rig.player.next();
    settle("playlist requested", || rig.hits(path) == 1).await;
    rig.player.pause();
    settle("playlist appended", || rig.player.tracks().len() == 3).await;
    assert_eq!(current(&rig.player), Some(1));
    assert!(!rig.player.now().playing);
    rig.player.next();
    assert_eq!(current(&rig.player), Some(2));
    assert_eq!(rig.hits(path), 1);
}

#[tokio::test]
async fn next_during_a_cancelled_page_wait_uses_the_first_page_once() {
    let path = "/playlists/42/tracks";
    let delayed = page([1, 2], true).after(Duration::from_millis(100));
    let rig = rig(Script::default().on(path, [delayed, page([3], false)])).await;
    rig.player.play(
        track(1),
        Some(tracks([1])),
        Some(QueueContext {
            kind: QueueContextKind::Playlist,
            id: Some("42".into()),
        }),
    );
    rig.player.next();
    settle("playlist requested", || rig.hits(path) == 1).await;
    rig.player.pause();
    rig.player.next();
    settle("first playlist page", || current(&rig.player) == Some(2)).await;
    assert_eq!(rig.hits(path), 1);
    rig.player.next();
    settle("second playlist page", || current(&rig.player) == Some(3)).await;
    assert_eq!(rig.hits(path), 2);
}
