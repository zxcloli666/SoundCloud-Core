use std::sync::Arc;

use sc_chat::Clock;

pub(crate) struct Held(pub(crate) Arc<dyn Clock>);

impl sc_notify::Clock for Held {
    fn now_ms(&self) -> i64 {
        self.0.now_ms()
    }
}
