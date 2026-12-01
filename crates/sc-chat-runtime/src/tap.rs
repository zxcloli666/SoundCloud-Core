use std::sync::Arc;

use sc_chat::{CoreEvent, Events};

use crate::status::{StatusCell, take_engine_part};

pub(crate) struct Tap {
    host: Arc<dyn Events>,
    status: Arc<StatusCell>,
}

impl Tap {
    pub(crate) fn new(host: Arc<dyn Events>, status: Arc<StatusCell>) -> Self {
        Self { host, status }
    }
}

impl Events for Tap {
    fn emit(&self, event: CoreEvent) {
        match event {
            CoreEvent::Status(engine) => self
                .status
                .update(|status| take_engine_part(&mut status.chat, &engine)),
            event => self.host.emit(event),
        }
    }
}
