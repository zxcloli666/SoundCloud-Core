use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::{Harness, VideoReply, VideoServer, calm, track, vid, wait_disk, wait_now, wait_sync};
use sc_app::Change;
use sc_video::{NOW_KEY, SYNC_KEY, file_name};
use serde_json::json;

#[tokio::test]
async fn video_silences_slices_while_not_drawing_warms_cache_and_catches_up_on_show() {
    let server = VideoServer::start().await;
    let url1 = server.put("cur.mp4", VideoReply::Bytes(vec![1; 128]));
    let url2 = server.put("next.mp4", VideoReply::Bytes(vec![2; 128]));
    let h = Harness::build(&server.base, calm());
    h.app
        .dispatch("settings.patch", json!({ "video_enabled": true }))
        .await
        .unwrap();
    h.app
        .dispatch("video.set_env", json!({ "h264": true }))
        .await
        .unwrap();
    h.app
        .dispatch(
            "video.claim",
            json!({ "id": "bg", "host": "player-background" }),
        )
        .await
        .unwrap();

    h.app.set_surface("app", false);
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(!h.app.drawing());

    let mut changes = h.app.store().bus().subscribe();
    let writes = Arc::new(AtomicUsize::new(0));
    let count = writes.clone();
    let task = tokio::spawn(async move {
        while let Ok(change) = changes.recv().await {
            if let Change::Slice(slice) = change
                && (slice.key.as_ref() == NOW_KEY || slice.key.as_ref() == SYNC_KEY)
            {
                count.fetch_add(1, Ordering::SeqCst);
            }
        }
    });

    let t1 = track(1, 20_000, vec![vid("clip", url1.clone(), 0, true)]);
    let t2 = track(2, 20_000, vec![vid("loop", url2.clone(), 0, true)]);
    h.player.play(t1.clone(), Some(vec![t1, t2]), None);
    h.player.set_clock(1.0, true);

    let cache = h.video.cache();
    let name1 = file_name(&url1);
    let name2 = file_name(&url2);
    wait_disk(&cache, |dir| {
        dir.join(&name1).is_file() && dir.join(&name2).is_file()
    })
    .await;

    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(writes.load(Ordering::SeqCst), 0);
    assert_eq!(server.hits("cur.mp4"), 1);
    assert_eq!(server.hits("next.mp4"), 1);
    task.abort();

    h.app.set_surface("app", true);
    let now = wait_now(&h.app, |n| {
        n.track.as_deref() == Some("soundcloud:tracks:1") && n.src.is_some()
    })
    .await;
    let sync = wait_sync(&h.app, |s| s.playing).await;
    assert!(now.src.is_some());
    assert!(sync.playing);
    assert_eq!(server.hits("cur.mp4"), 1);
}
