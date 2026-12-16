use wreq::Method;
use wreq::header::{CONTENT_LENGTH, HeaderMap, HeaderName, HeaderValue};

const DROPPED: [&str; 3] = ["host", "content-length", "connection"];

pub fn outgoing(method: &Method, headers: &[(String, String)], has_body: bool) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (name, value) in headers {
        if DROPPED
            .iter()
            .any(|dropped| name.eq_ignore_ascii_case(dropped))
        {
            continue;
        }
        if let (Ok(name), Ok(value)) = (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_str(value),
        ) {
            map.append(name, value);
        }
    }
    if !has_body && matches!(*method, Method::POST | Method::PUT) {
        map.insert(CONTENT_LENGTH, HeaderValue::from_static("0"));
    }
    map
}

pub(super) fn incoming(headers: &HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                String::from_utf8_lossy(value.as_bytes()).into_owned(),
            )
        })
        .collect()
}
