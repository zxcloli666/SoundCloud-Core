use std::sync::Weak;

use sc_chat::async_trait;
use sc_chat_runtime::BeforeWipe;

use crate::backdrop::{HIDDEN_FILE, Hidden};
use crate::chat::{Chat, Inner};
use crate::saved;

pub(crate) struct Wipe(pub(crate) Weak<Inner>);

#[async_trait]
impl BeforeWipe for Wipe {
    async fn before_wipe(&self) {
        if let Some(inner) = self.0.upgrade() {
            Chat(inner).forget_part_c();
        }
    }
}

impl Chat {
    pub(crate) fn forget_part_c(&self) {
        {
            let mut guard = self.state();
            let state = &mut *guard;
            state.notes.seen.clear();
            state.notes.history.clear();
            state.embeds.clear();
            state.backdrops.limited.clear();
            state.backdrops.hidden.clear();
            saved::write(&self.0.dir.join(HIDDEN_FILE), &Hidden::default());
            for thread in state.threads.values_mut() {
                thread.compose.album = None;
                thread.compose.attached.clear();
            }
            self.forget_toasts(state);
            self.forget_storage(state);
            let slices = &self.0.slices;
            for (conv, _) in state.galleries.drain() {
                slices.galleries.remove(&conv.to_string());
            }
            for (id, _) in state.pictures.drain() {
                slices.pictures.remove(&id.to_string());
            }
            for key in slices.backdrops.ids() {
                slices.backdrops.remove(&key);
            }
        }
        self.forget_uploads();
        self.republish_compose();
    }
}
