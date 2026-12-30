use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use sc_net::{FetchRequest, Head, Net};

const TIMEOUT_MS: u64 = 30_000;
pub(crate) const MAX_BODY_BYTES: usize = 20 * 1024 * 1024;
static NEXT_ID: AtomicU32 = AtomicU32::new(0xD000_0000);

pub(crate) struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json<T: serde::de::DeserializeOwned>(&self) -> Result<T, serde_json::Error> {
        serde_json::from_slice(&self.body)
    }
}

pub(crate) async fn get(
    net: &Net,
    url: String,
    headers: Vec<(String, String)>,
    cancel: &AtomicBool,
) -> Result<Reply, String> {
    send(net, "GET", url, headers, None, cancel).await
}

pub(crate) async fn post_json(
    net: &Net,
    url: String,
    headers: Vec<(String, String)>,
    body: &serde_json::Value,
    cancel: &AtomicBool,
) -> Result<Reply, String> {
    let mut headers = headers;
    headers.push(("content-type".to_string(), "application/json".to_string()));
    let encoded = serde_json::to_string(body).map_err(|error| error.to_string())?;
    send(net, "POST", url, headers, Some(encoded), cancel).await
}

pub(crate) async fn post_form(
    net: &Net,
    url: String,
    headers: Vec<(String, String)>,
    fields: &[(&str, &str)],
    cancel: &AtomicBool,
) -> Result<Reply, String> {
    let mut headers = headers;
    headers.push((
        "content-type".to_string(),
        "application/x-www-form-urlencoded".to_string(),
    ));
    let body = {
        let mut encoder = url::form_urlencoded::Serializer::new(String::new());
        for (key, value) in fields {
            encoder.append_pair(key, value);
        }
        encoder.finish()
    };
    send(net, "POST", url, headers, Some(body), cancel).await
}

async fn send(
    net: &Net,
    method: &str,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
    cancel: &AtomicBool,
) -> Result<Reply, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".to_string());
    }
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let request = FetchRequest {
        id,
        url,
        method: method.to_string(),
        headers,
        body: body.map(Into::into),
        timeout_ms: Some(TIMEOUT_MS),
        route: None,
        long_poll: false,
        trace: None,
    };
    let response = net.fetch(request).await;
    match response.head {
        Head::Answer { status, .. } if response.body.len() > MAX_BODY_BYTES => {
            Err(format!("response too large (HTTP {status})"))
        }
        Head::Answer { status, .. } => Ok(Reply {
            status,
            body: response.body,
        }),
        Head::Failed { error } => Err(error.message),
    }
}
