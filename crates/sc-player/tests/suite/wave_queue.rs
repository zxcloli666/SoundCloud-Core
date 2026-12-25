use std::time::Duration;

use crate::common::{Script, current, ids, page, rig, settle, track, tracks};
use sc_player::{QueueContext, QueueContextKind};

#[tokio::test]
async fn shuffled_playlist_includes_later_pages_before_the_first_page_runs_out() {
    let path = "/playlists/42/tracks";
    let script = Script::default().on(path, [page(1..=200, true), page(201..=300, false)]);
    let rig = rig(script).await;
    rig.player.set_shuffle(true);
    rig.player.play(
        track(5),
        Some(tracks(1..=200)),
        Some(QueueContext {
            kind: QueueContextKind::Playlist,
            id: Some("42".into()),
        }),
    );
    settle("whole playlist", || rig.player.tracks().len() == 300).await;
    let mut order = ids(&rig.player.tracks());
    assert_eq!(order[0], 5);
    assert!(order[1..200].iter().any(|&id| id > 200));
    order.sort_unstable();
    assert_eq!(order, (1..=300).collect::<Vec<_>>());
    assert_eq!(rig.hits(path), 2);
}

#[tokio::test]
async fn skipping_the_last_visible_track_during_shuffle_waits_for_the_playlist() {
    let path = "/playlists/42/tracks";
    let delayed = page(1..=6, false).after(Duration::from_millis(100));
    let rig = rig(Script::default().on(path, [delayed])).await;
    rig.player.set_shuffle(true);
    rig.player.play(
        track(1),
        Some(tracks([1])),
        Some(QueueContext {
            kind: QueueContextKind::Playlist,
            id: Some("42".into()),
        }),
    );
    settle("playlist started", || rig.hits(path) == 1).await;
    rig.player.next();
    settle("playlist continued", || {
        matches!(current(&rig.player), Some(2..=6))
    })
    .await;
    assert_eq!(rig.hits(path), 1);
}
