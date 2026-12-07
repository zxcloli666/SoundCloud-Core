use sc_chat::{CoreEvent, Events};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::chat::Chat;

pub(crate) struct Sink(UnboundedSender<CoreEvent>);

impl Sink {
    pub(crate) fn new() -> (Self, UnboundedReceiver<CoreEvent>) {
        let (sender, receiver) = unbounded_channel();
        (Self(sender), receiver)
    }
}

impl Events for Sink {
    fn emit(&self, event: CoreEvent) {
        let _ = self.0.send(event);
    }
}

impl Chat {
    pub(crate) async fn on_event(&self, event: CoreEvent) {
        let _ = self.0.core_events.send(event.clone());
        match event {
            CoreEvent::Sync(sync) => {
                self.0.refresh.notify_one();
                self.on_sync(&sync).await;
            }
            CoreEvent::Messages(messages) => {
                self.0.refresh.notify_one();
                if messages
                    .messages
                    .iter()
                    .any(|m| m.mine && !m.attachments.is_empty())
                {
                    self.0.media.uploads().kick();
                }
                self.on_messages(&messages).await;
                self.gallery_live(messages.conversation_id, &messages.messages);
                self.embeds_live(messages.conversation_id, &messages.messages);
                self.notify_messages(&messages).await;
            }
            CoreEvent::Gone(gone) => {
                self.forget_conversations(&gone.conversations);
                self.embeds_gone(&gone);
                self.gallery_gone(&gone);
                self.0.refresh.notify_one();
                self.on_gone(&gone).await;
            }
            CoreEvent::MediaUploads(uploads) => self.0.media.note_uploads(&uploads),
            CoreEvent::DeviceAdded(added) => {
                self.device_added(added.device);
                if let Err(error) = self.load_devices().await {
                    tracing::info!(%error, "chat devices were not read");
                }
            }
            CoreEvent::Status(_) | CoreEvent::Typing(_) => {}
        }
    }
}
