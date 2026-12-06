use sc_rpc::{EventMsg, SliceMsg};
use tokio::sync::broadcast;

const EVENTS_CAPACITY: usize = 64;

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Slice(SliceMsg),
    Event(EventMsg),
}

#[derive(Clone)]
pub struct Bus {
    sender: broadcast::Sender<Change>,
    events: broadcast::Sender<EventMsg>,
}

impl Bus {
    pub fn new(capacity: usize) -> Self {
        Self {
            sender: broadcast::Sender::new(capacity),
            events: broadcast::Sender::new(EVENTS_CAPACITY),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Change> {
        self.sender.subscribe()
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<EventMsg> {
        self.events.subscribe()
    }

    pub(crate) fn send(&self, change: Change) {
        if let Change::Event(ref event) = change {
            let _ = self.events.send(event.clone());
        }
        let _ = self.sender.send(change);
    }
}
