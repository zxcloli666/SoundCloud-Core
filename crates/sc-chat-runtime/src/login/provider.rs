use sc_chat::api::wire::LoginStatusView;
use sc_chat::{ChatResult, LoginBegin, LoginPoll, LoginState, LoginTarget};
use serde_json::json;

use super::exchange::Call;
use super::{
    POLL_TIMEOUT_MS, PROVIDER_START, PROVIDER_STATUS, START_TIMEOUT_MS, by_id, get, post, wire,
};
use crate::Runtime;

impl Runtime {
    pub async fn provider_begin(
        &self,
        provider: &str,
        target: LoginTarget,
    ) -> ChatResult<LoginBegin> {
        let inner = &self.inner;
        let (session, mode) = match target {
            LoginTarget::Fresh => (None, "login"),
            LoginTarget::Current => (Some(inner.current_session()?), "relogin"),
        };
        let signer = inner.swept_signer().await?;
        let body = json!({ "provider": provider, "mode": mode });
        let call = Call::new(post(PROVIDER_START, &body), session, START_TIMEOUT_MS);
        let (node, answer) = inner.start(&signer, &call).await?;
        let begun: LoginBegin = wire::decode(&answer)?;
        inner.lane.hold(&begun.login_request_id, signer, node);
        Ok(begun)
    }

    pub async fn provider_poll(&self, login_request_id: &str) -> ChatResult<LoginPoll> {
        let inner = &self.inner;
        let query = by_id(login_request_id)?;
        let (signer, order) = inner.following(login_request_id).await?;
        let call = Call::new(get(PROVIDER_STATUS, query), None, POLL_TIMEOUT_MS);
        let (_, answer) = inner.send(&order, &signer, &call).await?;
        let polled: LoginPoll = wire::decode::<LoginStatusView>(&answer)?.into();
        if polled.status != LoginState::Pending {
            inner.lane.release(login_request_id);
        }
        Ok(polled)
    }
}
