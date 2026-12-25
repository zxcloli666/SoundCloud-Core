use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::ClientError;

pub(crate) const PENDING_REF_DOC: &str = "partner-ref";
const SLUG_MIN: usize = 3;
const SLUG_MAX: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PartnerAttributionView {
    pub id: String,
    pub partner_id: String,
    pub partner_name: String,
    pub slug: String,
    pub choice: String,
    #[serde(default)]
    pub allowed_choices: Vec<String>,
    pub bonus_days: u32,
    pub discount_pct: u8,
    #[ts(type = "number")]
    pub expires_at: i64,
    #[ts(type = "number")]
    pub attached_at: i64,
    #[serde(default)]
    pub is_returning: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PartnerBonusView {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub ineligible_reason: Option<String>,
    #[serde(default)]
    pub attribution: Option<PartnerAttributionView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PendingPartnerRef {
    pub slug: String,
    #[serde(default)]
    pub choice: Option<String>,
    pub via: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PendingPartnerStore {
    #[serde(default)]
    pub pending: Option<PendingPartnerRef>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PartnerAttachResult {
    pub ok: bool,
    pub staged: bool,
    pub error: Option<String>,
    pub partner: PartnerBonusView,
}

pub fn normalize_partner_slug(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if !(SLUG_MIN..=SLUG_MAX).contains(&trimmed.len()) {
        return None;
    }
    if !trimmed
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return None;
    }
    Some(trimmed.to_ascii_lowercase())
}

pub(crate) fn normalize_choice(raw: Option<&str>) -> Option<String> {
    match raw.map(str::trim) {
        Some("days") => Some("days".to_string()),
        Some("discount") => Some("discount".to_string()),
        _ => None,
    }
}

pub(crate) fn normalize_via(raw: Option<&str>, fallback: &str) -> String {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => value.to_string(),
        None => fallback.to_string(),
    }
}

pub(crate) fn is_terminal_attach_error(error: &ClientError) -> bool {
    let ClientError::Status { status, code } = error else {
        return false;
    };
    if *status == 401 || *status == 408 || *status == 429 || *status >= 500 {
        return false;
    }
    let Some(code) = code.as_deref() else {
        return false;
    };
    matches!(
        code,
        "partner_link_not_found"
            | "partner_self_ref"
            | "partner_already_converted"
            | "partner_ineligible"
            | "invalid_slug"
            | "bad_slug"
            | "invalid_choice"
    ) || code.starts_with("partner_ineligible_")
}

pub(crate) fn client_error_code(error: &ClientError) -> String {
    match error {
        ClientError::Status { code: Some(c), .. } => c.clone(),
        ClientError::Status { status, .. } => format!("http_{status}"),
        ClientError::Network(_) => "network".to_string(),
        ClientError::Shape => "shape".to_string(),
        ClientError::Decode => "decode".to_string(),
    }
}
