use std::sync::{Arc, Mutex, PoisonError};

use sc_chat::{ChatStatus, CoreEvent, Events};
use sc_chat_runtime::Runtime;

#[uniffi::export(with_foreign)]
pub trait ChatListener: Send + Sync {
    fn on_event(&self, event: CoreEvent);
}

pub struct Feed(pub Arc<dyn ChatListener>);

impl Events for Feed {
    fn emit(&self, event: CoreEvent) {
        self.0.on_event(event);
    }
}

pub type Shown = Arc<Mutex<ChatStatus>>;

pub fn shown(shown: &Shown) -> ChatStatus {
    shown.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

pub fn relay_status(rt: &Runtime, listener: Arc<dyn ChatListener>) -> Shown {
    let shown = Arc::new(Mutex::new(ChatStatus::off()));
    let mine = shown.clone();
    rt.observe(move |status| {
        if status.chat != self::shown(&mine) {
            listener.on_event(CoreEvent::Status(status.chat.clone()));
            *mine.lock().unwrap_or_else(PoisonError::into_inner) = status.chat.clone();
        }
    });
    shown
}
