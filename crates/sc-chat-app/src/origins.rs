use sc_chat::channel::{AUTH_PATH, CHANNEL_PATH};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origins {
    pub chat: String,
    pub auth: String,
    pub auth_star: Option<String>,
}

impl Origins {
    pub fn edge(api: &str, star: &str) -> Self {
        Self {
            chat: endpoint(api, CHANNEL_PATH),
            auth: endpoint(api, AUTH_PATH),
            auth_star: Some(endpoint(star, AUTH_PATH)),
        }
    }

    pub fn fixed(origin: &str) -> Self {
        Self {
            chat: endpoint(origin, CHANNEL_PATH),
            auth: endpoint(origin, AUTH_PATH),
            auth_star: None,
        }
    }
}

fn endpoint(origin: &str, path: &str) -> String {
    format!("{}{path}", origin.trim().trim_end_matches('/'))
}
