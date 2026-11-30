use sc_rpc::{EventMsg, SliceMsg};
use tokio::sync::broadcast;

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Slice(SliceMsg),
    Event(EventMsg),
}

#[derive(Clone)]
pub struct Bus {
    sender: broadcast::Sender<Change>,
}

impl Bus {
    pub fn new(capacity: usize) -> Self {
        Self {
            sender: broadcast::Sender::new(capacity),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Change> {
        self.sender.subscribe()
    }

    pub(crate) fn send(&self, change: Change) {
        let _ = self.sender.send(change);
    }
}
