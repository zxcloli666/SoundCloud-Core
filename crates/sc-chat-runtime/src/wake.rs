use std::sync::Arc;

use sc_chat::Millis;

use crate::Inner;

const TICK_MS: u64 = 5_000;
const SLACK_MS: Millis = 20_000;

pub(crate) struct WakeWatch {
    last_ms: Millis,
}

impl WakeWatch {
    pub(crate) fn new(now_ms: Millis) -> Self {
        Self { last_ms: now_ms }
    }

    pub(crate) fn woke(&mut self, now_ms: Millis) -> bool {
        let gap = now_ms - self.last_ms;
        self.last_ms = now_ms;
        gap > TICK_MS as Millis + SLACK_MS || gap < -SLACK_MS
    }
}

impl Inner {
    pub(crate) async fn watch_wake(self: Arc<Self>) {
        let mut watch = WakeWatch::new(self.clock.now_ms());
        loop {
            self.clock.sleep(TICK_MS).await;
            if watch.woke(self.clock.now_ms()) {
                tracing::info!("the machine woke up, chat reconnects");
                self.network_changed();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::WakeWatch;

    #[test]
    fn a_late_tick_means_the_machine_slept() {
        let mut watch = WakeWatch::new(0);
        assert!(!watch.woke(5_000));
        assert!(!watch.woke(16_000));
        assert!(watch.woke(16_000 + 90_000));
        assert!(!watch.woke(16_000 + 95_000));
        assert!(watch.woke(0));
    }
}
