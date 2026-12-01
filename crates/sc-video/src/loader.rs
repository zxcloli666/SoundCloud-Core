use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use tokio::sync::watch;

use crate::cache::VideoCache;
use crate::fetch::{self, Miss};
use crate::reel::{Gap, Reel};

const TRIES: usize = 3;
const LOOK_EVERY: Duration = Duration::from_millis(500);

struct FillingGuard<'a>(&'a watch::Sender<bool>);

impl Drop for FillingGuard<'_> {
    fn drop(&mut self) {
        self.0.send_replace(false);
    }
}

pub(crate) async fn work(
    weak: Weak<VideoCache>,
    mut poked: watch::Receiver<u64>,
    mut stop: watch::Receiver<bool>,
) {
    loop {
        if *stop.borrow_and_update() {
            return;
        }
        let next = {
            let Some(cache) = weak.upgrade() else {
                return;
            };
            let current = cache.desk().current();
            current.map(|reel| (cache, reel))
        };
        match next {
            Some((cache, reel)) => fill(&cache, &reel).await,
            None => {
                tokio::select! {
                    changed = poked.changed() => {
                        if changed.is_err() {
                            return;
                        }
                    }
                    changed = stop.changed() => {
                        if changed.is_err() || *stop.borrow_and_update() {
                            return;
                        }
                    }
                }
            }
        }
    }
}

async fn fill(cache: &VideoCache, reel: &Arc<Reel>) {
    let _guard = FillingGuard(&cache.filling);
    cache.filling.send_replace(true);
    let path = cache.dir.join(&reel.name);
    if tokio::fs::try_exists(&path).await.unwrap_or(false) {
        cache.desk().mark_cached(reel.name.clone());
        reel.close_cached();
        return;
    }
    let Some(gap) = reel.gap() else {
        reel.finish().await;
        return;
    };
    let at = AtomicU64::new(gap.start);
    tokio::select! {
        end = through_hops(cache, reel, &gap, &at) => {
            if let Err(err) = end {
                tracing::warn!(video = %reel.name, error = %err, "[Video] download failed");
                reel.fail(err);
            }
        }
        () = called_away(cache, reel, &gap, &at) => {}
    }
}

async fn through_hops(
    cache: &VideoCache,
    reel: &Reel,
    gap: &Gap,
    at: &AtomicU64,
) -> Result<(), String> {
    let mut last = String::new();
    for _ in 0..TRIES {
        let answer = fetch::ask(&cache.net, reel, gap, cache.timing).await?;
        match fetch::pull(&cache.net, answer, reel, at, cache.timing).await {
            Ok(()) => return Ok(()),
            Err(Miss::Stop(err)) => return Err(err),
            Err(Miss::Next(err)) => last = err,
        }
    }
    Err(last)
}

async fn called_away(cache: &VideoCache, reel: &Arc<Reel>, gap: &Gap, at: &AtomicU64) {
    let mut poked = cache.poke.subscribe();
    let mut stop = cache.shutdown.subscribe();
    loop {
        if *stop.borrow_and_update() {
            return;
        }
        let current = cache.desk().current();
        let mine = current.is_some_and(|current| Arc::ptr_eq(&current, reel));
        if !mine || reel.asks_elsewhere(gap, at.load(Ordering::Relaxed)) {
            return;
        }
        tokio::select! {
            _ = tokio::time::timeout(LOOK_EVERY, poked.changed()) => {}
            _ = stop.changed() => {}
        }
    }
}
