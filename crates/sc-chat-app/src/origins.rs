use sc_chat::channel::{AUTH_PATH, CHANNEL_PATH};
use sc_chat_media::Wire;
use sc_net::Net;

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
