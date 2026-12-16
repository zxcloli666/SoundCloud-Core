use sc_net::NetKind;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::call::Call;
use crate::error::ApiError;

pub(super) const LOGGED_BODY: usize = 300;

pub(super) fn url_of(base: &str, call: &Call) -> String {
    let mut url = format!("{base}{}", call.path);
    if !call.query.is_empty() {
        let query = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(&call.query)
            .finish();
        url.push(if call.path.contains('?') { '&' } else { '?' });
        url.push_str(&query);
    }
    url
}

pub(super) fn unreachable(kind: NetKind) -> bool {
    matches!(
        kind,
        NetKind::Timeout | NetKind::Dns | NetKind::Connect | NetKind::Tls | NetKind::Reset
    )
}

pub(super) fn reportable(call: &Call, error: &ApiError) -> bool {
    let serious = match error {
        ApiError::Status { status, .. } => *status >= 500,
        ApiError::Net { kind, .. } => *kind != NetKind::Aborted,
        ApiError::Decode(_) => false,
    };
    serious && !call.path.starts_with("/diag/") && call.path != "/diag"
}

pub(super) fn error_class(error: &ApiError) -> &'static str {
    match error {
        ApiError::Status { .. } => "ApiError",
        ApiError::Net { kind, .. } => match kind {
            NetKind::Timeout => "TimeoutError",
            NetKind::Dns => "DnsError",
            NetKind::Connect => "ConnectError",
            NetKind::Tls => "TlsError",
            NetKind::Reset => "ResetError",
            NetKind::Body => "BodyError",
            NetKind::Aborted => "AbortError",
            NetKind::Other => "NetError",
        },
        ApiError::Decode(_) => "DecodeError",
    }
}

pub(super) fn short(text: &str) -> &str {
    if text.len() <= LOGGED_BODY {
        return text;
    }
    let cut = (0..=LOGGED_BODY)
        .rev()
        .find(|at| text.is_char_boundary(*at))
        .unwrap_or(0);
    &text[..cut]
}

pub(super) fn decode<T: DeserializeOwned>(body: &[u8]) -> Result<T, ApiError> {
    if body.is_empty() {
        return serde_json::from_value(Value::Null)
            .map_err(|error| ApiError::Decode(error.to_string()));
    }
    serde_json::from_slice(body).or_else(|error| {
        let text = Value::String(String::from_utf8_lossy(body).into_owned());
        serde_json::from_value(text).map_err(|_| ApiError::Decode(error.to_string()))
    })
}
