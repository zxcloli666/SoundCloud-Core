use std::sync::{Arc, Weak};

use sc_chat::Events;
use sc_chat::store::ExpiryTimer;
use sc_chat::store::expiry::NAP_MAX_MS;

use crate::{Core, Inner};

const SOONEST_MS: u64 = 1_000;

impl Inner {
    pub(crate) fn watch_expiry(self: &Arc<Self>, core: &Arc<Core>) {
        let inner = self.clone();
        let core = Arc::downgrade(core);
        self.spawn(async move { inner.sweep_while_open(core).await });
    }

    async fn sweep_while_open(&self, core: Weak<Core>) {
        while let Some(open) = self.still_open(&core) {
            let generation = self.signals.generation();
            let events: Arc<dyn Events> = self.tap.clone();
            let timer = ExpiryTimer::new(open.store.clone(), self.clock.clone(), events);
            drop(open);
            let swept = self.rt.spawn_blocking(move || timer.sweep()).await;
            let nap = swept.ok().and_then(Result::ok).unwrap_or(NAP_MAX_MS);
            self.pause(nap_of(nap), generation).await;
        }
    }

    fn still_open(&self, core: &Weak<Core>) -> Option<Arc<Core>> {
        let core = core.upgrade()?;
        self.core().filter(|open| Arc::ptr_eq(open, &core))
    }
}

pub(crate) fn nap_of(nap_ms: u64) -> u64 {
    nap_ms.clamp(SOONEST_MS, NAP_MAX_MS)
}

#[cfg(test)]
mod tests {
    use super::nap_of;

    #[test]
    fn the_expiry_sweep_naps_between_a_second_and_its_cap() {
        assert_eq!(nap_of(0), 1_000);
        assert_eq!(nap_of(3_000), 3_000);
        assert_eq!(nap_of(900_000), 15_000);
    }
}
