use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use sc_chat::{Clock, ConvId, CoreEvent, Events, TypingEvent};
use tokio::runtime::Handle;

use crate::status::{StatusCell, take_engine_part};

pub(crate) const TYPING_FOR_MS: u64 = 6_000;

pub(crate) struct Tap {
    host: Arc<dyn Events>,
    status: Arc<StatusCell>,
    clock: Arc<dyn Clock>,
    rt: Handle,
    shown: Arc<Mutex<HashMap<ConvId, u64>>>,
    stamps: AtomicU64,
}

impl Tap {
    pub(crate) fn new(
        host: Arc<dyn Events>,
        status: Arc<StatusCell>,
        clock: Arc<dyn Clock>,
        rt: Handle,
    ) -> Self {
        Self {
            host,
            status,
            clock,
            rt,
            shown: Arc::new(Mutex::new(HashMap::new())),
            stamps: AtomicU64::new(0),
        }
    }

    fn show_typing(&self, typing: &TypingEvent) {
        let conversation_id = typing.conversation_id;
        let mut shown = self.shown.lock().unwrap_or_else(PoisonError::into_inner);
        if typing.users.is_empty() {
            shown.remove(&conversation_id);
            drop(shown);
            self.status.update(|status| {
                status.typing.remove(&conversation_id);
            });
            return;
        }
        let stamp = self.stamps.fetch_add(1, Ordering::Relaxed);
        shown.insert(conversation_id, stamp);
        drop(shown);
        let users = typing.users.clone();
        self.status.update(|status| {
            status.typing.insert(conversation_id, users);
        });
        let clock = self.clock.clone();
        let status = self.status.clone();
        let shown = self.shown.clone();
        self.rt.spawn(async move {
            clock.sleep(TYPING_FOR_MS).await;
            let mut shown = shown.lock().unwrap_or_else(PoisonError::into_inner);
            if shown.get(&conversation_id) != Some(&stamp) {
                return;
            }
            shown.remove(&conversation_id);
            drop(shown);
            status.update(|status| {
                status.typing.remove(&conversation_id);
            });
        });
    }

    pub(crate) fn forget_typing(&self) {
        self.shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        self.status.update(|status| status.typing.clear());
    }
}

impl Events for Tap {
    fn emit(&self, event: CoreEvent) {
        match event {
            CoreEvent::Status(engine) => self
                .status
                .update(|status| take_engine_part(&mut status.chat, &engine)),
            CoreEvent::Typing(typing) => {
                self.show_typing(&typing);
                self.host.emit(CoreEvent::Typing(typing));
            }
            event => self.host.emit(event),
        }
    }
}
