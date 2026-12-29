use sc_chat::ConvId;

use crate::chat::Chat;

impl Chat {
    pub(crate) fn bring_up(&self) {
        self.0.media.uploads().kick();
        let weak = self.weak();
        self.0.handle.spawn(async move {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let chat = Chat(inner);
            if let Err(error) = chat.load_devices().await {
                tracing::info!(%error, "chat devices were not read");
            }
            for conv in chat.open_threads() {
                let turn = chat.state().threads.get(&conv).map(|thread| thread.opened);
                if let Some(turn) = turn {
                    let _ = chat.reload(conv, turn).await;
                }
            }
        });
    }

    pub(crate) fn forget_part_b(&self) {
        let convs: Vec<ConvId> = self.state().threads.drain().map(|(conv, _)| conv).collect();
        for conv in convs {
            self.unpublish_thread(conv);
        }
        self.forget_people();
        self.forget_search();
        self.forget_devices();
        self.forget_public();
    }

    pub(crate) fn republish_compose(&self) {
        for conv in self.open_threads() {
            self.publish_compose(conv);
        }
    }
}
