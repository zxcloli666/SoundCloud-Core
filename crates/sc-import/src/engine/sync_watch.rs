use std::sync::Arc;

use sc_auth::AuthChange;
use tokio::sync::broadcast::error::RecvError;

use crate::engine::Import;

impl Import {
    pub(crate) fn start_sync_loop(&self) {
        let weak = Arc::downgrade(&self.0);
        let first = self.0.timing.sync_first_tick;
        let every = self.0.timing.sync_tick;
        self.0.runtime.spawn(async move {
            if !first.is_zero() {
                tokio::time::sleep(first).await;
            }
            loop {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                Import(inner).sync_tick().await;
                if every.is_zero() {
                    return;
                }
                tokio::time::sleep(every).await;
            }
        });
    }

    pub(crate) fn watch_auth(&self) {
        let mut changes = self.0.auth.subscribe();
        let weak = Arc::downgrade(&self.0);
        self.0.runtime.spawn(async move {
            loop {
                let change = changes.recv().await;
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let import = Import(inner);
                match change {
                    Ok(AuthChange::Premium(on)) => import.set_premium(on),
                    Ok(AuthChange::SignedOut) => {
                        import.set_premium(false);
                        import.follow_account(String::new()).await;
                    }
                    Ok(_) => {}
                    Err(RecvError::Lagged(_)) => import.set_premium(import.0.auth.premium()),
                    Err(RecvError::Closed) => return,
                }
            }
        });
    }

    fn set_premium(&self, on: bool) {
        let mut state = self.lock();
        state.premium = on;
        self.publish_sync_with(&state);
    }

    pub(super) fn sync_allowed(&self) -> bool {
        self.0.auth.premium() && self.0.auth.logged_in()
    }
}
