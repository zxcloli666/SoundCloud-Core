use std::sync::atomic::{AtomicU32, Ordering};

use sc_net::{FetchRequest, Head, Net};

use crate::error::ApiError;

const TIMEOUT_MS: u64 = 20_000;
static NEXT_ID: AtomicU32 = AtomicU32::new(0xC000_0000);

pub struct Reply {
    pub status: u16,
    pub text: String,
}

pub async fn send(
    net: &Net,
    method: &str,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
) -> Result<Reply, ApiError> {
    let request = FetchRequest {
        id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        url,
        method: method.into(),
        headers,
        body: body.map(Into::into),
        timeout_ms: Some(TIMEOUT_MS),
        route: None,
        long_poll: false,
        trace: None,
    };
    let response = net.fetch(request).await;
    match response.head {
        Head::Answer { status, .. } => Ok(Reply {
            status,
            text: String::from_utf8_lossy(&response.body).into_owned(),
        }),
        Head::Failed { error } => Err(ApiError::network(error.message)),
    }
}
