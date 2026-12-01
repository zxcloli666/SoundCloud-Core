mod queue;
mod sealed;

use std::sync::Arc;

use sc_chat::Clock;
use sc_chat::media::MediaWorker;
use sc_chat_runtime::Runtime;
use tokio::runtime::Handle;
use tokio::sync::Semaphore;

const PREPARE_SLOTS: usize = 2;

pub struct Media {
    rt: Arc<Runtime>,
    handle: Handle,
    clock: Arc<dyn Clock>,
    worker: MediaWorker,
    preparing: Arc<Semaphore>,
}

impl Media {
    pub fn new(rt: Arc<Runtime>, handle: Handle, clock: Arc<dyn Clock>) -> Self {
        Self {
            rt,
            handle,
            clock,
            worker: MediaWorker::default(),
            preparing: Arc::new(Semaphore::new(PREPARE_SLOTS)),
        }
    }
}
