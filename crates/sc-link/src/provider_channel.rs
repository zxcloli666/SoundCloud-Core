use sc_api::Call;
use sc_chat::{ChatError, LoginBegin, LoginPoll, LoginTarget};
use serde_json::json;

use crate::channel::{Channel, Way};
use crate::fail::Fail;

impl Channel {
    pub(crate) async fn provider_begin(
        &self,
        provider: &str,
        target: LoginTarget,
        way: Way,
    ) -> Result<(LoginBegin, bool), Fail> {
        if let Some(sealed) = self.sealed.as_ref().filter(|_| !way.plain) {
            match sealed.provider_begin(provider, target).await {
                Ok(begun) => return Ok((begun, true)),
                Err(ChatError::Disabled) => {
                    tracing::info!("sealed provider login is off, plain flow")
                }
                Err(error) => return Err(error.into()),
            }
        }
        if way.sealed_only {
            return Err(Fail::Disabled);
        }
        let mode = match target {
            LoginTarget::Fresh => "login",
            LoginTarget::Current => "relogin",
        };
        Ok((self.provider_start_plain(provider, mode).await?, false))
    }

    pub(crate) async fn provider_start_plain(
        &self,
        provider: &str,
        mode: &str,
    ) -> Result<LoginBegin, Fail> {
        let call = Call::post(format!("/auth/providers/{provider}/start"))
            .json(&json!({ "mode": mode }))
            .quiet();
        Ok(self.api.call::<LoginBegin>(call).await?)
    }

    pub(crate) async fn provider_poll(&self, id: &str) -> Option<LoginPoll> {
        self.sealed.as_ref()?.provider_poll(id).await.ok()
    }
}
