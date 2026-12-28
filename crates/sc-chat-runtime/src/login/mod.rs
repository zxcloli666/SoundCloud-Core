mod exchange;
mod flow;
mod lane;
mod node;
mod pow;
mod provider;
mod wire;

use sc_chat::channel::InnerCall;
use sc_chat::{ChatError, ChatResult};
use serde_json::Value;
use uuid::Uuid;

pub(crate) use lane::Lane;
pub(crate) use node::Nodes;

pub(crate) const LOGIN: &str = "/auth/login";
pub(crate) const LOGIN_STATUS: &str = "/auth/login/status";
pub(crate) const PROVIDER_START: &str = "/auth/providers/start";
pub(crate) const PROVIDER_STATUS: &str = "/auth/providers/status";
pub(crate) const LINK_CREATE: &str = "/auth/link/create";
pub(crate) const LINK_CLAIM: &str = "/auth/link/claim";
pub(crate) const LINK_STATUS: &str = "/auth/link/status";

pub(crate) const START_TIMEOUT_MS: u64 = 8_000;
pub(crate) const POLL_TIMEOUT_MS: u64 = 10_000;

pub(crate) fn get(path: &str, query: String) -> InnerCall {
    InnerCall {
        method: "GET".to_owned(),
        path: path.to_owned(),
        query,
        body: Vec::new(),
    }
}

pub(crate) fn post(path: &str, body: &Value) -> InnerCall {
    InnerCall {
        method: "POST".to_owned(),
        path: path.to_owned(),
        query: String::new(),
        body: body.to_string().into_bytes(),
    }
}

pub(crate) fn by_id(request_id: &str) -> ChatResult<String> {
    let id = Uuid::parse_str(request_id).map_err(|_| ChatError::Invalid)?;
    Ok(format!("id={id}"))
}

#[cfg(test)]
mod pow_tests;
#[cfg(test)]
mod tests;
