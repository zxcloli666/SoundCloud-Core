use std::sync::Arc;

use sc_chat::{ChatError, ChatResult, KeyStorage};
use serde::{Deserialize, Serialize};

use crate::local::remove_database;
use crate::{Core, Inner, Keys};

const CLOSE_WAIT_MS: u64 = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ResetPlan {
    File,
    Probe,
    InPlace,
}

impl Inner {
    pub(crate) fn reset_plan(&self) -> ResetPlan {
        choose_plan(
            self.core().is_some(),
            cfg!(windows),
            self.vault.storage(),
            self.vault.reset_lately(),
        )
    }

    pub(crate) async fn reset_keys(&self) -> ChatResult<()> {
        let _lifecycle = self.lifecycle.lock().await;
        let plan = self.reset_plan();
        let identity = self.api.identity();
        let was_out = self.session.logged_out();
        self.session.log_out();
        let reset = self.wipe_held(Keys::Reset(plan)).await;
        match (&reset, identity) {
            (Ok(()), Some(identity)) => self.remove_on_server(identity),
            (Err(_), _) if !was_out => self.session.log_in(),
            _ => {}
        }
        tracing::info!(?plan, done = reset.is_ok(), "chat keys reset");
        self.signals.restart();
        reset
    }

    pub(crate) async fn reset_local(
        &self,
        core: Option<Arc<Core>>,
        plan: ResetPlan,
    ) -> ChatResult<()> {
        if let Some(core) = core {
            self.close(core).await;
        }
        let vault = self.vault.clone();
        let dir = self.dir.clone();
        self.rt
            .spawn_blocking(move || vault.reset(plan).and_then(|()| remove_database(&dir)))
            .await
            .unwrap_or(Err(ChatError::Internal))
    }

    async fn close(&self, core: Arc<Core>) {
        let mut closed = core.closed();
        drop(core);
        tokio::select! {
            _ = closed.wait_for(|closed| *closed) => {}
            () = self.clock.sleep(CLOSE_WAIT_MS) => {
                tracing::warn!("the chat store is still open, the reset goes on");
            }
        }
    }
}

pub fn choose_plan(
    chats_open: bool,
    windows: bool,
    storage: KeyStorage,
    reset_lately: bool,
) -> ResetPlan {
    if storage == KeyStorage::File || reset_lately {
        ResetPlan::File
    } else if chats_open {
        ResetPlan::InPlace
    } else if windows {
        ResetPlan::Probe
    } else {
        ResetPlan::File
    }
}

#[cfg(test)]
mod tests {
    use sc_chat::KeyStorage::{File, Os};

    use super::{ResetPlan, choose_plan};

    #[test]
    fn a_reset_asks_the_os_only_when_it_can_still_answer() {
        for windows in [false, true] {
            assert_eq!(choose_plan(true, windows, Os, false), ResetPlan::InPlace);
            assert_eq!(choose_plan(true, windows, Os, true), ResetPlan::File);
            assert_eq!(choose_plan(true, windows, File, false), ResetPlan::File);
            assert_eq!(choose_plan(false, windows, File, false), ResetPlan::File);
            assert_eq!(choose_plan(false, windows, Os, true), ResetPlan::File);
        }
        assert_eq!(choose_plan(false, false, Os, false), ResetPlan::File);
        assert_eq!(choose_plan(false, true, Os, false), ResetPlan::Probe);
    }

    #[test]
    fn the_plan_has_the_wire_names_the_keychain_markers_use() {
        assert_eq!(
            serde_json::to_value([ResetPlan::File, ResetPlan::Probe, ResetPlan::InPlace]).unwrap(),
            serde_json::json!(["file", "probe", "in_place"])
        );
    }
}
