use std::sync::Arc;

use sc_chat::api::Identity;
use sc_chat::{ChatError, ChatPhase, UserId};

use crate::halt::Halt;
use crate::session::Seen;
use crate::{Core, Inner, Keys};

impl Inner {
    pub(crate) async fn bring_up(
        self: &Arc<Self>,
        seen: &Seen,
        failures: &mut u32,
    ) -> Result<Arc<Core>, Halt> {
        let Some(session_id) = seen.token.clone() else {
            return Err(Halt::Phase(ChatPhase::SignedOut));
        };
        if self.vault.denied() {
            self.set_core(None);
            return Err(Halt::Phase(ChatPhase::KeychainDenied));
        }
        if self.session.logged_out() {
            return Err(Halt::Phase(ChatPhase::Unbound));
        }
        self.status.update(|status| {
            if status.chat.phase != ChatPhase::KeychainUnavailable {
                status.chat.phase = ChatPhase::Starting;
            }
        });
        let core = self.open_core(failures).await;
        self.current(seen)?;
        let core = core?;
        self.adopt_identity(
            Identity {
                session_id,
                device_id: core.device_id,
                keys: core.keys.clone(),
            },
            seen,
        )
        .await?;
        self.status
            .update(|status| status.chat.phase = ChatPhase::Starting);
        let view = self.api.config().await;
        self.current(seen)?;
        let view = view.map_err(|error| self.fail(&error, failures))?;
        let user_id = view.user_id.clone();
        let config = self.adopt_config(view);
        if !config.enabled {
            return Err(Halt::Phase(ChatPhase::Off));
        }
        let registration = self.registration();
        let device = self.api.register_device(&registration).await;
        self.current(seen)?;
        let device = device.map_err(|error| {
            self.limited(&error, config.limits.devices_max)
                .unwrap_or_else(|| self.fail(&error, failures))
        })?;
        self.unlimited();
        self.status
            .update(|status| status.chat.device_id = Some(device.id));
        self.refresh_caps(&registration).await;
        self.current(seen)?;
        if let Some(user_id) = user_id {
            self.adopt_user(&core, user_id, seen, failures).await?;
        }
        if self.vault.denied() {
            self.set_core(None);
            return Err(Halt::Phase(ChatPhase::KeychainDenied));
        }
        self.status
            .update(|status| status.chat.phase = ChatPhase::Ready);
        let inner = self.clone();
        let seen = seen.clone();
        self.spawn(async move { inner.refresh_settings(&seen).await });
        Ok(core)
    }

    pub(crate) fn current(&self, seen: &Seen) -> Result<(), Halt> {
        if self.session.seen() == *seen {
            Ok(())
        } else {
            Err(Halt::Restart)
        }
    }

    async fn adopt_identity(&self, identity: Identity, seen: &Seen) -> Result<(), Halt> {
        let _lifecycle = self.lifecycle.lock().await;
        self.current(seen)?;
        self.api.set_identity(Some(identity));
        Ok(())
    }

    async fn adopt_user(
        &self,
        core: &Arc<Core>,
        user_id: UserId,
        seen: &Seen,
        failures: &mut u32,
    ) -> Result<(), Halt> {
        let store = core.store.clone();
        let me = user_id.clone();
        let other_account = self
            .rt
            .spawn_blocking(move || {
                let other = store.me()?.is_some_and(|known| known != me);
                if !other {
                    store.set_me(&me)?;
                }
                Ok(other)
            })
            .await
            .unwrap_or(Err(ChatError::Internal));
        self.current(seen)?;
        let other_account = other_account.map_err(|error| self.fail(&error, failures))?;
        if other_account {
            tracing::info!("chat store belongs to another account, wiping it");
            let _ = self.wipe(Keys::Keep).await;
            return Err(Halt::Restart);
        }
        core.sync.set_user(Some(user_id.clone()));
        self.status
            .update(|status| status.chat.user_id = Some(user_id));
        Ok(())
    }
}
