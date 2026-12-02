use std::sync::Arc;

use bytes::Bytes;
use tokio::sync::{broadcast, watch};

const BACKLOG: usize = 8;

struct Shared {
    name: Arc<str>,
    frames: broadcast::Sender<Bytes>,
    listeners: watch::Sender<usize>,
}

#[derive(Clone)]
pub struct Stream(Arc<Shared>);

pub struct Listener {
    shared: Arc<Shared>,
    frames: broadcast::Receiver<Bytes>,
}

impl Stream {
    pub(crate) fn new(name: &str) -> Self {
        Self(Arc::new(Shared {
            name: name.into(),
            frames: broadcast::channel(BACKLOG).0,
            listeners: watch::channel(0).0,
        }))
    }

    pub fn name(&self) -> &str {
        &self.0.name
    }

    pub fn listening(&self) -> bool {
        *self.0.listeners.borrow() > 0
    }

    pub fn listeners(&self) -> watch::Receiver<usize> {
        self.0.listeners.subscribe()
    }

    pub fn publish(&self, frame: Bytes) {
        let _ = self.0.frames.send(frame);
    }

    pub(crate) fn listen(&self) -> Listener {
        let shared = self.0.clone();
        let frames = shared.frames.subscribe();
        shared.listeners.send_modify(|count| *count += 1);
        Listener { shared, frames }
    }
}

impl Listener {
    pub async fn next(&mut self) -> Option<Bytes> {
        loop {
            match self.frames.recv().await {
                Ok(frame) => return Some(frame),
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }

    pub fn name(&self) -> &str {
        &self.shared.name
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.shared
            .listeners
            .send_modify(|count| *count = count.saturating_sub(1));
    }
}
