use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use sc_chat::{ChatResult, ConvId, Millis};

use crate::Runtime;

pub(crate) const TYPING_EVERY_MS: Millis = 3_000;

#[derive(Default)]
pub(crate) struct Sent(Mutex<HashMap<ConvId, Millis>>);

impl Sent {
    pub(crate) fn allow(&self, conversation_id: ConvId, now: Millis) -> bool {
        let mut sent = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        sent.retain(|_, at| now - *at < TYPING_EVERY_MS && *at <= now);
        if sent.contains_key(&conversation_id) {
            return false;
        }
        sent.insert(conversation_id, now);
        true
    }

    pub(crate) fn forget(&self, conversation_id: ConvId) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&conversation_id);
    }

    pub(crate) fn clear(&self) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

impl Runtime {
    pub async fn typing(&self, conversation_id: ConvId) -> ChatResult<()> {
        let inner = &self.inner;
        if !inner.sent.allow(conversation_id, inner.clock.now_ms()) {
            return Ok(());
        }
        let sent = inner.api.typing(conversation_id).await;
        if sent.is_err() {
            inner.sent.forget(conversation_id);
        }
        sent
    }
}
