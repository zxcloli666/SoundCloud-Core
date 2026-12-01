use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::runtime::Handle;

use crate::reel::{CommitHook, Reel};
use crate::waiters::{NEAR, RUN_MIN, STARVED};

fn reel(on_commit: Option<CommitHook>) -> (tempfile::TempDir, Arc<Reel>) {
    let dir = tempfile::tempdir().unwrap();
    let reel = Reel::new(
        dir.path(),
        "a.mp4",
        "https://storage/video/a.mp4",
        Handle::current(),
        None,
        on_commit,
    );
    (dir, Arc::new(reel))
}

#[tokio::test]
async fn deferred_rename_waits_for_readers_and_blocks_attach_while_committing() {
    let commits = Arc::new(AtomicUsize::new(0));
    let commits_ref = commits.clone();
    let (dir, reel) = reel(Some(Arc::new(move |_| {
        commits_ref.fetch_add(1, Ordering::SeqCst);
    })));
    let guard = reel.attach_reader().unwrap();
    reel.learn(10).unwrap();
    tokio::fs::write(reel.part(), [1u8; 10]).await.unwrap();
    reel.landed(0..10);
    reel.finish().await;
    assert!(!reel.loading());
    assert!(reel.alive());
    assert!(!reel.evictable());
    assert!(reel.part().exists());
    assert!(!dir.path().join("a.mp4").exists());
    drop(guard);
    assert!(reel.attach_reader().is_none());
    reel.wait_closed().await;
    assert!(!reel.alive());
    assert!(dir.path().join("a.mp4").exists());
    assert!(!reel.part().exists());
    assert_eq!(commits.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn newer_reader_takes_priority_over_older_and_starved_is_served() {
    let (_dir, reel) = reel(None);
    reel.learn(1 << 30).unwrap();
    let r1 = {
        let reel = reel.clone();
        tokio::spawn(async move { reel.ready(1, 0, || {}).await })
    };
    tokio::task::yield_now().await;
    let first = reel.gap().unwrap();
    assert!(!reel.asks_elsewhere(&first, 0));
    let r2 = {
        let reel = reel.clone();
        tokio::spawn(async move { reel.ready(2, NEAR * 40, || {}).await })
    };
    tokio::task::yield_now().await;
    assert!(reel.asks_elsewhere(&first, 0));
    let second = reel.gap().unwrap();
    assert_eq!((second.start, second.reader), (NEAR * 40, 2));
    tokio::time::sleep(STARVED).await;
    assert!(!reel.asks_elsewhere(&second, NEAR * 40));
    assert!(reel.asks_elsewhere(&second, NEAR * 40 + RUN_MIN));
    r1.abort();
    r2.abort();
}
