use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::sync::{Notify, watch};

pub(crate) struct Signals {
    generation: watch::Sender<u64>,
    stop: watch::Sender<bool>,
    retry: Notify,
    retry_asked: AtomicBool,
}

impl Signals {
    pub(crate) fn new() -> Self {
        Self {
            generation: watch::Sender::new(0),
            stop: watch::Sender::new(false),
            retry: Notify::new(),
            retry_asked: AtomicBool::new(false),
        }
    }

    pub(crate) fn generation(&self) -> u64 {
        *self.generation.borrow()
    }

    pub(crate) fn restart(&self) {
        self.generation.send_modify(|generation| *generation += 1);
    }

    pub(crate) async fn restarted(&self, since: u64) {
        let mut generation = self.generation.subscribe();
        let _ = generation.wait_for(|current| *current != since).await;
    }

    pub(crate) fn stop(&self) {
        self.stop.send_replace(true);
    }

    pub(crate) fn stopped(&self) -> impl Future<Output = ()> + Send + 'static {
        let mut stop = self.stop.subscribe();
        async move {
            let _ = stop.wait_for(|stopped| *stopped).await;
        }
    }

    pub(crate) fn ask_retry(&self) {
        self.retry_asked.store(true, Ordering::SeqCst);
        self.retry.notify_waiters();
    }

    pub(crate) fn forget_retry(&self) {
        self.retry_asked.store(false, Ordering::SeqCst);
    }

    pub(crate) async fn retried_or(&self, wait: impl Future<Output = ()>) {
        let asked = self.retry.notified();
        tokio::pin!(asked);
        asked.as_mut().enable();
        if self.retry_asked.swap(false, Ordering::SeqCst) {
            return;
        }
        tokio::select! {
            () = wait => {}
            () = asked => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::Signals;

    #[tokio::test]
    async fn a_restart_reaches_every_waiter() {
        let signals = Arc::new(Signals::new());
        let generation = signals.generation();
        let waiters: Vec<_> = (0..3)
            .map(|_| {
                let signals = signals.clone();
                tokio::spawn(async move { signals.restarted(generation).await })
            })
            .collect();
        signals.restart();
        for waiter in waiters {
            waiter.await.unwrap();
        }
        assert_eq!(signals.generation(), generation + 1);
    }

    #[tokio::test]
    async fn a_retry_asked_before_the_wait_ends_it_at_once() {
        let signals = Signals::new();
        signals.ask_retry();
        signals.retried_or(std::future::pending()).await;
    }

    #[tokio::test]
    async fn a_forgotten_retry_does_not_end_the_wait() {
        let signals = Signals::new();
        signals.ask_retry();
        signals.forget_retry();
        signals.retried_or(async {}).await;
        assert!(
            !signals
                .retry_asked
                .load(std::sync::atomic::Ordering::SeqCst)
        );
    }

    #[tokio::test]
    async fn stop_reaches_a_waiter_made_before_it() {
        let signals = Signals::new();
        let stopped = signals.stopped();
        signals.stop();
        stopped.await;
    }
}
