use std::sync::LazyLock;

use regex::Regex;

const NO_STREAM: &str = "no stream available";

static URLS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)\b(https?|scproxy)://[^\s"')\],;]+"#).unwrap());
static BEARER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(Bearer)\s+[A-Za-z0-9._~-]+").unwrap());
static SECRETS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(oauth_token|token|sig|signature|client_id|x-session-id)=([^&\s]+)").unwrap()
});
static DANGLING_FROM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s+from\s*($|[):;,.])").unwrap());
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s{2,}").unwrap());
static SPACE_BEFORE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+([):;,.])").unwrap());

pub(crate) fn no_stream(error: &str) -> bool {
    error.to_lowercase().contains(NO_STREAM)
}

pub(crate) fn clean_error(error: &str) -> Option<String> {
    let trimmed = error.trim();
    let unquoted = trimmed
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(trimmed)
        .trim();
    let text = URLS.replace_all(unquoted, "");
    let text = BEARER.replace_all(&text, "$1 [redacted]");
    let text = SECRETS.replace_all(&text, "$1=[redacted]");
    let text = DANGLING_FROM.replace_all(&text, " $1");
    let text = SPACES.replace_all(&text, " ");
    let text = SPACE_BEFORE.replace_all(&text, "$1");
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_and_secrets_never_reach_the_user() {
        let raw = "\"api: HTTP 500 from https://api.example/tracks/1/stream?client_id=abc, Bearer abc.def token=xyz\"";
        assert_eq!(
            clean_error(raw).as_deref(),
            Some("api: HTTP 500, Bearer [redacted] token=[redacted]")
        );
    }

    #[test]
    fn an_empty_error_has_no_text() {
        assert_eq!(clean_error("  \"\" "), None);
        assert_eq!(clean_error("https://x.test/a"), None);
    }

    #[test]
    fn the_no_stream_answer_is_found_in_any_case() {
        assert!(no_stream("api: HTTP 404: No stream available"));
        assert!(!no_stream("api: HTTP 404: not found"));
    }
}
