use std::sync::Arc;

use sc_chat::Transport;
use sc_chat::api::SealedExchange;
use sc_chat::channel::{AUTH_PATH, CHANNEL_PATH, Channel};
use sc_chat_media::Wire;
use sc_chat_runtime::Parts;
use sc_net::Net;
use tokio::runtime::Handle;
use tokio::sync::watch;

use crate::Deps;
use crate::events::Sink;
use crate::transport::NetTransport;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origins {
    pub chat: String,
    pub auth: String,
    pub auth_star: Option<String>,
    pub direct_media: bool,
}

impl Origins {
    pub fn edge(api: &str, star: &str) -> Self {
        Self {
            chat: endpoint(api, CHANNEL_PATH),
            auth: endpoint(api, AUTH_PATH),
            auth_star: Some(endpoint(star, AUTH_PATH)),
            direct_media: false,
        }
    }

    pub fn fixed(origin: &str) -> Self {
        Self {
            chat: endpoint(origin, CHANNEL_PATH),
            auth: endpoint(origin, AUTH_PATH),
            auth_star: None,
            direct_media: true,
        }
    }

    pub(crate) fn media_wire(&self, net: &Net) -> Wire {
        match self.direct_media {
            true => Wire::direct(net),
            false => Wire::of(net),
        }
    }
}

fn endpoint(origin: &str, path: &str) -> String {
    format!("{}{path}", origin.trim().trim_end_matches('/'))
}

pub(crate) fn runtime_parts(
    deps: &Deps,
    handle: Handle,
    sink: Sink,
    foreground: &watch::Sender<bool>,
) -> Parts {
    let channel = Arc::new(match deps.ock {
        Some(pin) => Channel::with_pins(deps.clock.clone(), vec![pin]),
        None => Channel::new(deps.clock.clone()),
    });
    let chat = Arc::new(NetTransport::new(deps.net.clone(), &deps.origins.chat));
    let star = deps
        .origins
        .auth_star
        .as_ref()
        .map(|url| Arc::new(NetTransport::new(deps.net.clone(), url)) as Arc<dyn Transport>);
    Parts {
        runtime: handle,
        dir: deps.dir.clone(),
        device: deps.device.clone(),
        wake: deps.wake,
        public_watch: deps.public_watch,
        clock: deps.clock.clone(),
        transport: Arc::new(NetTransport::new(deps.net.clone(), &deps.origins.auth)),
        star,
        exchange: Some(Arc::new(SealedExchange::new(channel.clone(), chat))),
        channel: Some(channel),
        vault: deps.vault.clone(),
        events: Arc::new(sink),
        session: deps.auth.token(),
        foreground: foreground.subscribe(),
    }
}
