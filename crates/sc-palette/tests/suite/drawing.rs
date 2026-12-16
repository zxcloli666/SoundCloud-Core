use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::{png, rig, track};
use sc_app::Change;
use sc_palette::CURRENT_KEY;

#[tokio::test]
async fn palette_sleeps_while_not_drawing_and_catches_up_once_on_show() {
    let rig = rig().await;
    let cover1 = "https://i1.sndcdn.com/artworks-101-large.png";
    let cover2 = "https://i1.sndcdn.com/artworks-102-large.png";
    let t200_1 = "https://i1.sndcdn.com/artworks-101-t200x200.png";
    let t200_2 = "https://i1.sndcdn.com/artworks-102-t200x200.png";
    let t500_1 = "https://i1.sndcdn.com/artworks-101-t500x500.png";
    let t500_2 = "https://i1.sndcdn.com/artworks-102-t500x500.png";
    rig.images.mount(t200_1, png([220, 40, 40]));
    rig.images.mount(t500_1, png([220, 40, 40]));
    rig.images.mount(t200_2, png([30, 180, 90]));
    rig.images.mount(t500_2, png([30, 180, 90]));

    rig.app.set_surface("app", false);
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(!rig.app.drawing());

    let mut changes = rig.changes();
    let writes = Arc::new(AtomicUsize::new(0));
    let count = writes.clone();
    let task = tokio::spawn(async move {
        while let Ok(change) = changes.recv().await {
            if let Change::Slice(slice) = change
                && slice.key.as_ref() == CURRENT_KEY
            {
                count.fetch_add(1, Ordering::SeqCst);
            }
        }
    });

    let t1 = track(101, Some(cover1), None);
    let t2 = track(102, Some(cover2), None);
    rig.player.play(t1, Some(vec![t2.clone()]), None);
    tokio::time::sleep(Duration::from_millis(120)).await;
    rig.player.play(t2, None, None);
    tokio::time::sleep(Duration::from_millis(150)).await;

    assert_eq!(rig.images.count(t200_1), 0);
    assert_eq!(rig.images.count(t500_1), 0);
    assert_eq!(rig.images.count(t200_2), 0);
    assert_eq!(rig.images.count(t500_2), 0);
    assert_eq!(writes.load(Ordering::SeqCst), 0);
    task.abort();

    rig.app.set_surface("app", true);
    rig.until("palette catches up to track 102", || {
        rig.palette
            .current()
            .and_then(|p| p.cover)
            .and_then(|c| c.accent)
            .is_some()
    })
    .await;
    assert_eq!(rig.images.count(t200_1), 0);
    assert_eq!(rig.images.count(t500_1), 0);
    assert_eq!(rig.images.count(t200_2), 1);
    assert_eq!(rig.images.count(t500_2), 1);
}
