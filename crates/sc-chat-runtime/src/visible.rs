use std::sync::Arc;
use std::sync::atomic::Ordering;

use tokio::sync::watch;

use crate::Inner;

impl Inner {
    pub(crate) async fn watch_foreground(self: Arc<Self>, mut foreground: watch::Receiver<bool>) {
        loop {
            let visible = *foreground.borrow_and_update();
            self.set_visible(visible);
            if foreground.changed().await.is_err() {
                return;
            }
        }
    }

    fn set_visible(&self, visible: bool) {
        if self.visible.swap(visible, Ordering::Relaxed) == visible {
            return;
        }
        self.status.update(|status| status.chat.visible = visible);
        self.public.poke();
        if let Some(core) = self.core() {
            core.sync.set_visible(visible);
        }
    }
}
