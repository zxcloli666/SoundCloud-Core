use serde::Serialize;
use ts_rs::TS;

use crate::call::Call;
use crate::error::ApiError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApiEvent {
    SessionRejected,
    RateLimited,
    SessionWorks,
    PremiumSuspect,
    MainBack,
    Refused(Refusal),
    RequestFailed {
        service: String,
        path: String,
        class: String,
        message: String,
        trace: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct Refusal {
    pub method: String,
    pub path: String,
    pub status: u16,
    pub code: Option<String>,
    pub retry_after: Option<u64>,
    pub blocked: bool,
}

impl Refusal {
    pub(crate) fn of(call: &Call, status: u16, error: &ApiError) -> Self {
        Self {
            method: call.method.to_string(),
            path: call.path.clone(),
            status,
            code: error.code(),
            retry_after: error.retry_after(),
            blocked: error.blocked(),
        }
    }
}
