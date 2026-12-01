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
    pub(crate) fn on_event(&self, event: CoreEvent) {
        match event {
            CoreEvent::Sync(_) | CoreEvent::Messages(_) => self.0.refresh.notify_one(),
            CoreEvent::Gone(gone) => {
                self.forget_conversations(&gone.conversations);
                self.0.refresh.notify_one();
            }
            CoreEvent::MediaUploads(uploads) => self.0.media.note_uploads(&uploads),
            CoreEvent::Status(_) | CoreEvent::Typing(_) | CoreEvent::DeviceAdded(_) => {}
        }
    }
}
