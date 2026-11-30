use std::error::Error as _;
use std::time::Duration;

use sc_net::wreq::{Response, StatusCode, header};

use crate::refusal::REFUSAL_TTL;
use crate::write::DownloadError;

const ERROR_TEXT_MAX: usize = 220;

pub(crate) struct Miss {
    pub err: String,
    pub refused: Option<Duration>,
}

impl Miss {
    pub(crate) fn unasked(err: &str) -> Self {
        Self {
            err: err.to_string(),
            refused: Some(Duration::ZERO),
        }
    }
}

impl From<String> for Miss {
    fn from(err: String) -> Self {
        Self { err, refused: None }
    }
}

pub(crate) async fn http_failure(status: StatusCode, response: Response) -> DownloadError {
    let wait = retry_after(&response).filter(|_| status == StatusCode::TOO_MANY_REQUESTS);
    let body = match response.text().await {
        Ok(body) => normalize_error_body(&body),
        Err(error) => Some(format!(
            "failed to read response body: {}",
            describe_error(error)
        )),
    };
    let head = match wait {
        Some(secs) => format!("HTTP {status}, retry after {secs} s"),
        None => format!("HTTP {status}"),
    };
    let message = match body {
        Some(body) => format!("{head}: {body}"),
        None => head,
    };
    let fatal = status.is_client_error() && !matches!(status.as_u16(), 408 | 421 | 429);
    if fatal || wait.is_some() {
        DownloadError::Fatal(message)
    } else {
        DownloadError::Retryable(message)
    }
}

fn retry_after(response: &Response) -> Option<u64> {
    response
        .headers()
        .get(header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()
}

pub(crate) fn refused_for(err: &str) -> Option<Duration> {
    if err.starts_with("HTTP 403 ") {
        return Some(REFUSAL_TTL);
    }
    let wait = err
        .strip_prefix("HTTP 429 ")?
        .split_once(", retry after ")?
        .1;
    let secs = wait.split_once(' ')?.0.parse().ok()?;
    Some(Duration::from_secs(secs))
}

pub(crate) fn refused_by_both(a: Option<Duration>, b: Option<Duration>) -> Option<Duration> {
    a.zip(b).map(|(a, b)| a.max(b))
}

fn truncate(text: &str, max_chars: usize) -> String {
    let cut: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        format!("{}...", cut.trim_end())
    } else {
        cut
    }
}

fn json_error(value: &serde_json::Value) -> Option<String> {
    let text = |value: &serde_json::Value, key: &str| value.get(key)?.as_str().map(str::to_string);
    if let Some(message) = text(value, "message") {
        return Some(message);
    }
    if let Some(error) = text(value, "error") {
        return Some(error);
    }
    let parts: Vec<String> = value
        .get("errors")?
        .as_array()?
        .iter()
        .filter_map(|entry| {
            text(entry, "error_message")
                .or_else(|| text(entry, "message"))
                .or_else(|| text(entry, "error"))
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join("; "))
}

fn normalize_error_body(body: &str) -> Option<String> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return None;
    }
    let compact = match serde_json::from_str::<serde_json::Value>(trimmed) {
        Ok(value) => json_error(&value).unwrap_or_else(|| value.to_string()),
        Err(_) => trimmed.to_string(),
    };
    let single_line = compact.split_whitespace().collect::<Vec<_>>().join(" ");
    (!single_line.is_empty()).then(|| truncate(&single_line, ERROR_TEXT_MAX))
}

pub(crate) fn describe_error(error: sc_net::wreq::Error) -> String {
    let kinds = [
        (error.is_timeout(), "timeout"),
        (error.is_connect(), "connect"),
        (error.is_redirect(), "redirect"),
        (error.is_body(), "body"),
        (error.is_decode(), "decode"),
        (error.is_request(), "request"),
    ];
    let mut details: Vec<String> = kinds
        .iter()
        .find(|(hit, _)| *hit)
        .map(|(_, name)| name.to_string())
        .into_iter()
        .collect();
    if let Some(status) = error.status() {
        details.push(format!("HTTP {status}"));
    }
    let mut causes: Vec<String> = Vec::new();
    let mut source = error.source();
    while let Some(next) = source {
        let text = next.to_string();
        if !text.is_empty() && !causes.contains(&text) {
            causes.push(text);
        }
        source = next.source();
    }
    let mut message = error.without_uri().to_string();
    if !details.is_empty() {
        message.push_str(&format!(" [{}]", details.join(", ")));
    }
    if !causes.is_empty() {
        message.push_str(&format!(": {}", causes.join(": ")));
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_403_or_a_timed_429_reads_as_a_refused_tier() {
        assert_eq!(refused_for("HTTP 403 Forbidden: no"), Some(REFUSAL_TTL));
        assert_eq!(
            refused_for("HTTP 429 Too Many Requests, retry after 90 s: busy"),
            Some(Duration::from_secs(90))
        );
        assert_eq!(refused_for("HTTP 429 Too Many Requests: busy"), None);
        assert_eq!(refused_for("HTTP 500 boom"), None);
        assert_eq!(refused_for("ticket refused on the next route (401)"), None);
    }

    #[test]
    fn both_paths_must_refuse_and_the_longer_hold_wins() {
        let a = Some(Duration::from_secs(5));
        let b = Some(Duration::from_secs(9));
        assert_eq!(refused_by_both(a, b), b);
        assert_eq!(refused_by_both(a, None), None);
        assert_eq!(refused_by_both(None, None), None);
    }

    #[test]
    fn error_bodies_become_one_short_line() {
        assert_eq!(normalize_error_body("  \n "), None);
        assert_eq!(
            normalize_error_body(r#"{"message":"free hq busy"}"#).as_deref(),
            Some("free hq busy")
        );
        assert_eq!(
            normalize_error_body(r#"{"errors":[{"error_message":"a"},{"message":"b"}]}"#)
                .as_deref(),
            Some("a; b")
        );
        assert_eq!(
            normalize_error_body("one\n  two\tthree").as_deref(),
            Some("one two three")
        );
        let long = "x".repeat(400);
        let cut = normalize_error_body(&long).unwrap();
        assert!(cut.ends_with("...") && cut.chars().count() == ERROR_TEXT_MAX + 3);
    }
}
