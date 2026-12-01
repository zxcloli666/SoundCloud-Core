use std::sync::Arc;

use sc_chat::{ChatError, ChatPhase, ChatResult, Events, KeyStore};

use crate::halt::{Halt, keychain_unavailable};
use crate::{Core, Inner};

impl Inner {
    pub(crate) async fn open_core(self: &Arc<Self>, failures: &mut u32) -> Result<Arc<Core>, Halt> {
        match self.local_core().await {
            Ok(core) => Ok(core),
            Err(ChatError::KeychainDenied) => Err(Halt::Phase(ChatPhase::KeychainDenied)),
            Err(ChatError::Keychain) => {
                *failures += 1;
                if self.fell_back().await {
                    Err(Halt::Retry(0))
                } else {
                    Err(keychain_unavailable(*failures))
                }
            }
            Err(error) => Err(self.fail(&error, failures)),
        }
    }

    pub(crate) async fn local_core(self: &Arc<Self>) -> ChatResult<Arc<Core>> {
        let _lifecycle = self.lifecycle.lock().await;
        if let Some(core) = self.core() {
            return Ok(core);
        }
        let inner = self.clone();
        let core = self
            .rt
            .spawn_blocking(move || {
                inner.vault.sweep()?;
                let keys: &dyn KeyStore = inner.vault.as_ref();
                let events: Arc<dyn Events> = inner.tap.clone();
                Core::open(&inner.dir, keys, inner.api.clone(), events)
            })
            .await
            .unwrap_or(Err(ChatError::Internal))?;
        let core = Arc::new(core);
        self.set_core(Some(core.clone()));
        self.watch_expiry(&core);
        self.note_keys();
        Ok(core)
    }

    pub(crate) fn note_keys(&self) {
        let storage = self.vault.storage();
        let plan = self.reset_plan();
        self.status.update(|status| {
            status.chat.key_storage = storage;
            status.reset_plan = plan;
        });
    }

    pub(crate) fn retry_keychain(&self) {
        let phase = self.status.read(|status| status.chat.phase);
        if matches!(
            phase,
            ChatPhase::KeychainDenied | ChatPhase::KeychainUnavailable
        ) || self.vault.denied()
        {
            self.vault.allow();
            self.signals.ask_retry();
        }
    }

    pub(crate) async fn refused(&self) {
        loop {
            let refused = self.vault.refusals().notified();
            tokio::pin!(refused);
            refused.as_mut().enable();
            if self.vault.denied() {
                return;
            }
            refused.await;
        }
    }

    async fn fell_back(&self) -> bool {
        let vault = self.vault.clone();
        let fell = self
            .rt
            .spawn_blocking(move || vault.may_fall_back() && vault.fall_back().is_ok())
            .await
            .unwrap_or(false);
        if fell {
            tracing::warn!("the os keychain is unavailable, chat keys moved to the file vault");
            self.note_keys();
        }
        fell
    }
}
