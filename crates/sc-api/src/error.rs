use sc_net::NetKind;

const QUIET: [(&str, u16); 9] = [
    ("search_timeout", 503),
    ("search_busy", 503),
    ("vibe_unavailable", 503),
    ("soundcloud_search_unavailable", 503),
    ("soundcloud_search_busy", 503),
    ("resolve_busy", 503),
    ("resolve_upstream_unavailable", 502),
    ("mobile_not_linked", 404),
    ("mobile_relink_required", 409),
];

const RATE_LIMIT_TEXTS: [&str; 3] = ["rate limit", "rate-limited", "too many requests"];
const BLOCKED_TEXTS: [&str; 4] = [
    "<!doctype",
    "<html",
    "cloudfront",
    "request could not be satisfied",
];

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ApiError {
    #[error("API {status}: {body}")]
    Status {
        status: u16,
        body: String,
        retry_after: Option<u64>,
    },
    #[error("net {kind:?}: {message}")]
    Net { kind: NetKind, message: String },
    #[error("bad answer: {0}")]
    Decode(String),
}

impl ApiError {
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Status { status, .. } => Some(*status),
            Self::Net { .. } | Self::Decode(_) => None,
        }
    }

    pub fn body(&self) -> &str {
        match self {
            Self::Status { body, .. } => body,
            Self::Net { .. } | Self::Decode(_) => "",
        }
    }

    pub fn retry_after(&self) -> Option<u64> {
        match self {
            Self::Status { retry_after, .. } => *retry_after,
            Self::Net { .. } | Self::Decode(_) => None,
        }
    }

    pub fn code(&self) -> Option<String> {
        let value: serde_json::Value = serde_json::from_str(self.body()).ok()?;
        value.get("code")?.as_str().map(str::to_string)
    }

    pub fn refresh_pending(&self) -> bool {
        self.status() == Some(503)
            && self
                .code()
                .is_some_and(|code| code.ends_with("_refresh_pending"))
    }

    pub fn quiet(&self) -> bool {
        let Some(code) = self.code() else {
            return false;
        };
        QUIET
            .iter()
            .any(|(quiet, status)| *quiet == code && Some(*status) == self.status())
    }

    pub fn rate_limited(&self) -> bool {
        if self.status() == Some(429) {
            return true;
        }
        let body = self.body().to_lowercase();
        RATE_LIMIT_TEXTS.iter().any(|text| body.contains(text))
    }

    pub fn blocked(&self) -> bool {
        let body = self.body().to_lowercase();
        self.code().as_deref() == Some("soundcloud_blocked")
            || BLOCKED_TEXTS.iter().any(|text| body.contains(text))
    }

    pub(crate) fn shed(&self) -> Option<u64> {
        if self.status() == Some(503) {
            self.retry_after()
        } else {
            None
        }
    }
}

pub(crate) fn retry_after(headers: &[(String, String)]) -> Option<u64> {
    let (_, value) = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("retry-after"))?;
    let seconds: f64 = value.trim().parse().ok()?;
    (seconds.is_finite() && seconds > 0.0).then(|| seconds.ceil() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(status: u16, body: &str) -> ApiError {
        ApiError::Status {
            status,
            body: body.to_string(),
            retry_after: None,
        }
    }

    #[test]
    fn the_code_comes_from_a_json_body() {
        assert_eq!(
            refused(503, r#"{"code":"search_busy"}"#).code().as_deref(),
            Some("search_busy")
        );
        assert_eq!(refused(503, "<html>").code(), None);
        assert_eq!(refused(503, r#"{"code":5}"#).code(), None);
    }

    #[test]
    fn quiet_answers_need_the_code_and_its_status() {
        assert!(refused(503, r#"{"code":"search_busy"}"#).quiet());
        assert!(refused(404, r#"{"code":"mobile_not_linked"}"#).quiet());
        assert!(!refused(500, r#"{"code":"search_busy"}"#).quiet());
        assert!(!refused(503, r#"{"code":"other"}"#).quiet());
    }

    #[test]
    fn refresh_pending_is_a_503_with_the_suffix() {
        assert!(refused(503, r#"{"code":"likes_refresh_pending"}"#).refresh_pending());
        assert!(!refused(502, r#"{"code":"likes_refresh_pending"}"#).refresh_pending());
        assert!(!refused(503, r#"{"code":"refresh"}"#).refresh_pending());
    }

    #[test]
    fn rate_limits_are_429_or_the_text() {
        assert!(refused(429, "").rate_limited());
        assert!(refused(500, "Rate Limit reached").rate_limited());
        assert!(refused(403, "too many requests").rate_limited());
        assert!(!refused(500, "boom").rate_limited());
    }

    #[test]
    fn a_proxy_page_reads_as_blocked() {
        assert!(refused(403, "<!DOCTYPE html><title>CloudFront</title>").blocked());
        assert!(refused(451, r#"{"code":"soundcloud_blocked"}"#).blocked());
        assert!(!refused(404, r#"{"code":"not_found"}"#).blocked());
    }

    #[test]
    fn retry_after_takes_positive_seconds() {
        let header = |value: &str| vec![("Retry-After".to_string(), value.to_string())];
        assert_eq!(retry_after(&header("30")), Some(30));
        assert_eq!(retry_after(&header("1.2")), Some(2));
        assert_eq!(retry_after(&header("0")), None);
        assert_eq!(retry_after(&header("soon")), None);
        assert_eq!(retry_after(&[]), None);
    }

    #[test]
    fn shed_is_a_503_with_retry_after() {
        let shed = ApiError::Status {
            status: 503,
            body: String::new(),
            retry_after: Some(7),
        };
        assert_eq!(shed.shed(), Some(7));
        let other = ApiError::Status {
            status: 502,
            body: String::new(),
            retry_after: Some(7),
        };
        assert_eq!(other.shed(), None);
    }
}
