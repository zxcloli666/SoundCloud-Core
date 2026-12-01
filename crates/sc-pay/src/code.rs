use serde::{Deserialize, Serialize};
use ts_rs::TS;

const STAR_BODY_LEN: usize = 16;
const JOIN_BODY_LEN: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayCodeKind {
    #[default]
    Star,
    Join,
}

impl PayCodeKind {
    pub const fn body_len(self) -> usize {
        match self {
            Self::Star => STAR_BODY_LEN,
            Self::Join => JOIN_BODY_LEN,
        }
    }

    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Star => "STAR",
            Self::Join => "JOIN",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedCode {
    pub kind: PayCodeKind,
    pub body: String,
    pub formatted: String,
    pub valid: bool,
}

pub fn parse_code(raw: &str) -> ParsedCode {
    let clean: String = raw
        .to_ascii_uppercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    let (kind, body) = if let Some(rest) = clean.strip_prefix("JOIN") {
        (PayCodeKind::Join, take_chars(rest, JOIN_BODY_LEN))
    } else {
        let rest = clean.strip_prefix("STAR").unwrap_or(&clean);
        (PayCodeKind::Star, take_chars(rest, STAR_BODY_LEN))
    };
    let formatted = format_code(kind, &body);
    let valid = body.len() == kind.body_len();
    ParsedCode {
        kind,
        body,
        formatted,
        valid,
    }
}

pub fn format_code(kind: PayCodeKind, body: &str) -> String {
    let mut out = String::from(kind.prefix());
    let bytes = body.as_bytes();
    for chunk in bytes.chunks(4) {
        out.push('-');
        out.push_str(std::str::from_utf8(chunk).unwrap_or_default());
    }
    out
}

fn take_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_star_and_join_codes() {
        let star = parse_code("star-abcd-1234-efgh-5678");
        assert_eq!(star.kind, PayCodeKind::Star);
        assert_eq!(star.body, "ABCD1234EFGH5678");
        assert_eq!(star.formatted, "STAR-ABCD-1234-EFGH-5678");
        assert!(star.valid);

        let join = parse_code("join ab12 cd34 ef56");
        assert_eq!(join.kind, PayCodeKind::Join);
        assert_eq!(join.body, "AB12CD34EF56");
        assert_eq!(join.formatted, "JOIN-AB12-CD34-EF56");
        assert!(join.valid);

        let partial = parse_code("AB12");
        assert_eq!(partial.kind, PayCodeKind::Star);
        assert_eq!(partial.formatted, "STAR-AB12");
        assert!(!partial.valid);
    }
}
