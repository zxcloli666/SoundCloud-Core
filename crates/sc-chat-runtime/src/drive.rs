use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::halt::Halt;
use crate::{Core, Inner};

const FIRST_FAILURE: u32 = 1;

impl Inner {
    pub(crate) async fn drive(&self, core: Arc<Core>, generation: u64) -> Halt {
        core.sync.set_visible(self.visible.load(Ordering::Relaxed));
        if let Some(config) = self.config() {
            core.sync.set_hold_cap(config.hold_max_ms);
        }
        tokio::select! {
            ran = core.sync.run(self.clock.as_ref()) => match ran {
                Ok(()) => Halt::Restart,
                Err(error) => self.halt(&error, FIRST_FAILURE),
            },
            () = self.signals.restarted(generation) => Halt::Restart,
            () = self.refused() => Halt::Restart,
        }
    }
}
