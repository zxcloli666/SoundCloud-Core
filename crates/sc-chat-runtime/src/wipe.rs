use std::sync::Arc;

use sc_chat::api::{Api, Identity};
use sc_chat::{ChatError, ChatResult, HistoryGate};

use crate::local::{remove_database, wipe_store};
use crate::{Core, Inner, ResetPlan};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keys {
    Keep,
    Wipe,
    Reset(ResetPlan),
}

impl Inner {
    pub(crate) async fn log_out(&self) -> ChatResult<()> {
        self.session.log_out();
        if let Err(error) = self.api.remove_this_device().await {
            tracing::info!(%error, "chat device was not removed on the server");
        }
        self.wipe(Keys::Wipe).await
    }

    pub(crate) async fn drop_device(&self) {
        let identity = self.api.identity();
        if let Err(error) = self.wipe(Keys::Wipe).await {
            tracing::warn!(%error, "chat wipe after a sign-out failed");
        }
        if let Some(identity) = identity {
            self.remove_on_server(identity);
        }
    }

    pub(crate) fn remove_on_server(&self, identity: Identity) {
        let api = Api::with_exchange(
            self.api.channel().clone(),
            self.api.transport().clone(),
            self.exchange.clone(),
        );
        api.set_identity(Some(identity));
        self.spawn(async move {
            if let Err(error) = api.remove_this_device().await {
                tracing::info!(%error, "old chat device was not removed on the server");
            }
        });
    }

    pub(crate) async fn wipe(&self, keys: Keys) -> ChatResult<()> {
        let _lifecycle = self.lifecycle.lock().await;
        self.wipe_held(keys).await
    }

    pub(crate) async fn wipe_held(&self, keys: Keys) -> ChatResult<()> {
        self.hooks.run().await;
        self.forget_user();
        self.unlimited();
        self.lane.release_all();
        let core = self.take_core();
        self.api.set_identity(None);
        self.session.wiped();
        self.signals.restart();
        let wiped = match keys {
            Keys::Reset(plan) => self.reset_local(core, plan).await,
            Keys::Keep | Keys::Wipe => self.wipe_local(core, keys == Keys::Wipe).await,
        };
        self.status.update(|status| {
            status.chat.device_id = None;
            status.chat.history = HistoryGate::default();
            status.chat.unread = 0;
            status.chat.mentions = 0;
            status.chat.requests = 0;
        });
        self.note_keys();
        wiped
    }

    pub(crate) fn forget_user(&self) {
        self.tap.forget_typing();
        self.sent.clear();
        if let Some(core) = self.core() {
            core.sync.set_user(None);
        }
        self.status.update(|status| {
            status.chat.user_id = None;
            status.config = None;
            status.settings = None;
            status.blocked.clear();
        });
    }

    async fn wipe_local(&self, core: Option<Arc<Core>>, forget_device: bool) -> ChatResult<()> {
        let vault = self.vault.clone();
        let dir = self.dir.clone();
        self.rt
            .spawn_blocking(move || {
                let keys = if forget_device { vault.wipe() } else { Ok(()) };
                let local = match core {
                    Some(core) => wipe_store(&core.store, &dir),
                    None => remove_database(&dir),
                };
                keys.and(local)
            })
            .await
            .unwrap_or(Err(ChatError::Internal))
    }
}
