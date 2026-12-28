use std::sync::Arc;
use std::time::Duration;

use chrono::DateTime;
use sc_api::{Api, Call};
use sc_chat::{
    ChatError, LinkClaimed, LinkCreated, LinkMode, LinkPoll, LoginBegin, LoginPoll, LoginTarget,
};
use serde::Deserialize;
use serde_json::json;

use crate::fail::Fail;
use crate::qr::QrMode;
use crate::sealed::Sealed;

const POLL_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Default)]
pub(crate) struct Way {
    pub plain: bool,
    pub sealed_only: bool,
}

#[derive(Clone)]
pub(crate) struct Channel {
    pub(crate) api: Api,
    pub(crate) sealed: Option<Arc<dyn Sealed>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlainCreated {
    link_request_id: String,
    claim_token: String,
    expires_at: String,
}

impl Channel {
    pub(crate) fn new(api: Api, sealed: Option<Arc<dyn Sealed>>) -> Self {
        Self { api, sealed }
    }

    pub(crate) fn cancel(&self) {
        if let Some(sealed) = &self.sealed {
            sealed.cancel();
        }
    }

    pub(crate) async fn login_begin(
        &self,
        signed_in: bool,
        way: Way,
    ) -> Result<(LoginBegin, bool), Fail> {
        if let Some(sealed) = self.sealed.as_ref().filter(|_| !way.plain) {
            let target = if signed_in {
                LoginTarget::Current
            } else {
                LoginTarget::Fresh
            };
            match sealed.login_begin(target).await {
                Ok(begun) => return Ok((begun, true)),
                Err(ChatError::Disabled) => tracing::info!("sealed login is off, plain flow"),
                Err(error) => return Err(error.into()),
            }
        }
        if way.sealed_only {
            return Err(Fail::Disabled);
        }
        let call = Call::get("/auth/login").silent(&[429, 503]).quiet();
        let begun = self.api.call::<LoginBegin>(call).await?;
        Ok((begun, false))
    }

    pub(crate) async fn login_poll(&self, id: &str, sealed: bool) -> Option<LoginPoll> {
        match (&self.sealed, sealed) {
            (Some(channel), true) => channel.login_poll(id).await.ok(),
            _ => self.poll("/auth/login/status", id).await,
        }
    }

    pub(crate) async fn link_create(
        &self,
        mode: QrMode,
        plain: bool,
    ) -> Result<(LinkCreated, bool), Fail> {
        let mode = chat_mode(mode);
        if let Some(sealed) = self.sealed.as_ref().filter(|_| !plain) {
            match sealed.link_create(mode).await {
                Ok(created) => return Ok((created, true)),
                Err(ChatError::Disabled) => tracing::info!("sealed link is off, plain flow"),
                Err(error) => return Err(error.into()),
            }
        }
        let call = Call::post("/auth/link/create")
            .json(&json!({ "mode": mode }))
            .quiet();
        let created = self.api.call::<PlainCreated>(call).await?;
        Ok((
            LinkCreated {
                link_request_id: created.link_request_id,
                claim_token: created.claim_token,
                expires_at: expiry_of(&created.expires_at),
                mode,
            },
            false,
        ))
    }

    pub(crate) async fn link_claim(&self, mode: QrMode, token: &str) -> Result<LinkClaimed, Fail> {
        if let Some(sealed) = &self.sealed {
            match sealed.link_claim(chat_mode(mode), token).await {
                Ok(claimed) => return Ok(claimed),
                Err(ChatError::Disabled) => tracing::info!("sealed link claim is off, plain flow"),
                Err(error) => return Err(error.into()),
            }
        }
        let call = Call::post("/auth/link/claim")
            .json(&json!({ "claimToken": token }))
            .quiet();
        Ok(self.api.call::<LinkClaimed>(call).await?)
    }

    pub(crate) async fn link_poll(&self, id: &str, sealed: bool) -> Option<LinkPoll> {
        match (&self.sealed, sealed) {
            (Some(channel), true) => channel.link_poll(id).await.ok(),
            _ => self.poll("/auth/link/status", id).await,
        }
    }

    async fn poll<T: serde::de::DeserializeOwned>(&self, path: &str, id: &str) -> Option<T> {
        let call = Call::get(path)
            .query("id", id)
            .quiet()
            .timeout(POLL_TIMEOUT);
        self.api.call(call).await.ok()
    }
}

fn chat_mode(mode: QrMode) -> LinkMode {
    match mode {
        QrMode::Pull => LinkMode::Pull,
        QrMode::Push => LinkMode::Push,
    }
}

pub(crate) fn expiry_of(stamp: &str) -> i64 {
    let zoned = match stamp.ends_with(['Z', 'z']) || has_offset(stamp) {
        true => stamp.to_owned(),
        false => format!("{stamp}Z"),
    };
    DateTime::parse_from_rfc3339(&zoned).map_or(0, |at| at.timestamp_millis())
}

fn has_offset(stamp: &str) -> bool {
    let tail = stamp
        .get(stamp.len().saturating_sub(6)..)
        .unwrap_or_default();
    let bytes = tail.as_bytes();
    bytes.len() == 6 && matches!(bytes[0], b'+' | b'-') && bytes[3] == b':'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stamp_without_an_offset_reads_as_utc() {
        let with_z = expiry_of("2026-04-28T12:34:56.000Z");
        assert_eq!(with_z, 1_777_379_696_000);
        assert_eq!(expiry_of("2026-04-28T12:34:56.000"), with_z);
        assert_eq!(expiry_of("2026-04-28T14:34:56+02:00"), with_z);
        assert_eq!(expiry_of("not a date"), 0);
    }
}
