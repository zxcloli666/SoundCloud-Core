use std::sync::Arc;

use tokio::sync::watch;

use crate::Inner;
use crate::session::{AuthMove, auth_move};

impl Inner {
    pub(crate) async fn watch_session(self: Arc<Self>, mut token: watch::Receiver<Option<String>>) {
        while token.changed().await.is_ok() {
            let now = token.borrow_and_update().clone();
            self.session_moved(now.as_deref()).await;
        }
    }

    async fn session_moved(&self, token: Option<&str>) {
        let (was_signed_in, changed) = self.session.moved(token);
        let phase = self.status.read(|status| status.chat.phase);
        match auth_move(was_signed_in, token.is_some(), changed, phase) {
            AuthMove::DropDevice => self.drop_device().await,
            AuthMove::Restart => {
                self.enter(was_signed_in, token);
                self.signals.restart();
            }
            AuthMove::Follow => {
                self.enter(was_signed_in, token);
                self.follow();
            }
            AuthMove::Stay => {}
        }
    }

    fn enter(&self, was_signed_in: bool, token: Option<&str>) {
        if was_signed_in || !self.session.kept_out(token) {
            self.session.log_in();
        }
    }
}
