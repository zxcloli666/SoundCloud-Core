use crate::chat::Chat;

use super::{conv_usage, undo_window};

impl Chat {
    pub(crate) async fn storage_usage(&self) {
        let usage = self.0.runtime.api().media_usage().await;
        let config = self.0.runtime.config();
        let mut state = self.state();
        let shelf = &mut state.shelf;
        if let Some(cfg) = config {
            shelf.view.star = cfg.media.star;
            shelf.view.restore_window_s = undo_window(cfg.media.limits.restore_window_s);
        }
        match usage {
            Ok(usage) => {
                let total = usage.bytes.saturating_add(usage.reserved);
                shelf.view.used = total;
                shelf.view.reserved = usage.reserved;
                shelf.view.quota = usage.quota;
                shelf.view.files = usage.files;
                shelf.view.conversations =
                    usage.conversations.into_iter().map(conv_usage).collect();
                shelf
                    .view
                    .conversations
                    .sort_by_key(|a| std::cmp::Reverse(a.bytes));
                shelf.view.usage_loaded = true;
                shelf.view.usage_error = None;
                self.sync_config_meter(total, usage.quota);
            }
            Err(error) => {
                shelf.view.usage_error = Some(error);
            }
        }
        self.publish_storage(&state);
    }
}
