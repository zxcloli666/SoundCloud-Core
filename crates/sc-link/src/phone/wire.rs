use sc_api::{Api, ApiError, Call};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::view::{PhoneAccount, PhonePhase};

#[derive(Deserialize)]
pub(crate) struct Started {
    pub id: String,
    pub url: String,
    pub account: PhoneAccount,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Remote {
    Pending,
    Processing,
    Completed,
    Failed,
    Expired,
    AccountMismatch,
}

impl Remote {
    pub(crate) fn phase_after(self, current: PhonePhase) -> PhonePhase {
        if current.is_final() {
            return current;
        }
        match self {
            Self::Completed => PhonePhase::Completed,
            Self::AccountMismatch => PhonePhase::Mismatch,
            Self::Failed => PhonePhase::Failed,
            Self::Expired => PhonePhase::Expired,
            Self::Processing => PhonePhase::Received,
            Self::Pending => current,
        }
    }
}

#[derive(Deserialize)]
struct Answer {
    status: Remote,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Access {
    pub available: bool,
    pub linked: bool,
    pub status: Option<String>,
    pub plan: Option<String>,
    pub plan_seen_at: Option<String>,
    pub uq_opt_in: bool,
}

#[derive(Serialize)]
struct Choice {
    #[serde(rename = "optIn")]
    opt_in: bool,
}

pub(crate) async fn begin(api: &Api) -> Result<Started, ApiError> {
    api.call(Call::post("/auth/mobile/link").quiet()).await
}

pub(crate) async fn submit(api: &Api, id: &str, code: &str, state: &str) -> Result<(), ApiError> {
    let body = json!({ "id": id, "code": code, "state": state });
    let call = Call::post("/auth/mobile/link/callback").json(&body).quiet();
    api.call::<IgnoredAny>(call).await.map(drop)
}

pub(crate) async fn status(api: &Api, id: &str) -> Result<Remote, ApiError> {
    let call = Call::get("/auth/mobile/link/status")
        .query("id", id)
        .quiet();
    Ok(api.call::<Answer>(call).await?.status)
}

pub(crate) async fn unlink(api: &Api) -> Result<(), ApiError> {
    api.call::<IgnoredAny>(Call::delete("/auth/mobile").quiet())
        .await
        .map(drop)
}

pub(crate) async fn overview(api: &Api) -> Result<Option<Access>, ApiError> {
    let call = Call::get("/me/mobile").silent(&[403, 404]).quiet();
    match api.call::<Access>(call).await {
        Ok(access) => Ok(Some(access)),
        Err(error) if matches!(error.status(), Some(403 | 404)) => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) async fn choose_uq(api: &Api, opt_in: bool) -> Result<Access, ApiError> {
    let call = Call::put("/me/mobile/uq").json(&Choice { opt_in }).quiet();
    api.call(call).await
}
