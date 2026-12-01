use std::sync::Arc;

use sc_chat::Clock;
use sc_chat::api::Exchange;
use sc_chat::channel::Channel;

use crate::platform::ChatTransport;

#[derive(Default)]
pub struct Seams {
    pub clock: Option<Arc<dyn Clock>>,
    pub channel: Option<Arc<Channel>>,
    pub exchange: Option<Arc<dyn Exchange>>,
    pub star: Option<Arc<dyn ChatTransport>>,
}
