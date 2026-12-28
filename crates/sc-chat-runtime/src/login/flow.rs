use std::sync::Arc;
use std::sync::atomic::Ordering;

use sc_chat::api::wire::{LinkStatusView, LoginStatusView};
use sc_chat::channel::InnerAnswer;
use sc_chat::{
    ChatError, ChatResult, KeyStore, LinkClaimed, LinkCreated, LinkMode, LinkPoll, LinkState,
    LoginBegin, LoginPoll, LoginState, LoginTarget,
};
use serde_json::json;

use super::exchange::{Call, Signer};
use super::node::Node;
use super::{
    LINK_CLAIM, LINK_CREATE, LINK_STATUS, LOGIN, LOGIN_STATUS, POLL_TIMEOUT_MS, START_TIMEOUT_MS,
    by_id, get, post, wire,
};
use crate::{Inner, Runtime};

impl Runtime {
    pub async fn login_begin(&self, target: LoginTarget) -> ChatResult<LoginBegin> {
        let inner = &self.inner;
        let session = match target {
            LoginTarget::Fresh => None,
            LoginTarget::Current => Some(inner.current_session()?),
        };
        let signer = inner.swept_signer().await?;
        let call = Call::new(get(LOGIN, String::new()), session, START_TIMEOUT_MS);
        let (node, answer) = inner.start(&signer, &call).await?;
        let begun: LoginBegin = wire::decode(&answer)?;
        inner.lane.hold(&begun.login_request_id, signer, node);
        Ok(begun)
    }

    pub async fn login_poll(&self, login_request_id: &str) -> ChatResult<LoginPoll> {
        let inner = &self.inner;
        let query = by_id(login_request_id)?;
        let (signer, order) = inner.following(login_request_id).await?;
        let call = Call::new(get(LOGIN_STATUS, query), None, POLL_TIMEOUT_MS);
        let (_, answer) = inner.send(&order, &signer, &call).await?;
        let polled: LoginPoll = wire::decode::<LoginStatusView>(&answer)?.into();
        if polled.status != LoginState::Pending {
            inner.lane.release(login_request_id);
        }
        Ok(polled)
    }

    pub async fn link_create(&self, mode: LinkMode) -> ChatResult<LinkCreated> {
        let inner = &self.inner;
        let session = match mode {
            LinkMode::Pull => None,
            LinkMode::Push => Some(inner.current_session()?),
        };
        let signer = inner.swept_signer().await?;
        let body = json!({ "mode": mode });
        let call = Call::new(post(LINK_CREATE, &body), session, START_TIMEOUT_MS);
        let (node, answer) = inner.start(&signer, &call).await?;
        let created: LinkCreated = wire::decode(&answer)?;
        inner.lane.hold(&created.link_request_id, signer, node);
        Ok(created)
    }

    pub async fn link_claim(&self, mode: LinkMode, claim_token: &str) -> ChatResult<LinkClaimed> {
        let inner = &self.inner;
        let session = match mode {
            LinkMode::Pull => Some(inner.current_session()?),
            LinkMode::Push => None,
        };
        let signer = inner.swept_signer().await?;
        let body = json!({ "claimToken": claim_token });
        let call = Call::new(post(LINK_CLAIM, &body), session, START_TIMEOUT_MS);
        let (_, answer) = inner.start(&signer, &call).await?;
        wire::decode(&answer)
    }

    pub async fn link_poll(&self, link_request_id: &str) -> ChatResult<LinkPoll> {
        let inner = &self.inner;
        let query = by_id(link_request_id)?;
        let (signer, order) = inner.following(link_request_id).await?;
        let call = Call::new(get(LINK_STATUS, query), None, POLL_TIMEOUT_MS);
        let (_, answer) = inner.send(&order, &signer, &call).await?;
        let polled: LinkPoll = wire::decode::<LinkStatusView>(&answer)?.into();
        if polled.status != LinkState::Pending {
            inner.lane.release(link_request_id);
        }
        Ok(polled)
    }

    pub fn cancel_login(&self) {
        self.inner.lane.cancel();
    }
}

impl Inner {
    pub(super) fn current_session(&self) -> ChatResult<String> {
        self.session.token().ok_or(ChatError::NotReady)
    }

    pub(super) async fn start(
        &self,
        signer: &Signer,
        call: &Call,
    ) -> ChatResult<(Node, InnerAnswer)> {
        self.send(&self.nodes.order(), signer, call).await
    }

    pub(super) async fn send(
        &self,
        order: &[Node],
        signer: &Signer,
        call: &Call,
    ) -> ChatResult<(Node, InnerAnswer)> {
        let checking = |on: bool| self.note_checking(on);
        self.lane
            .send(&self.nodes, order, signer, call, &checking)
            .await
    }

    pub(super) async fn following(&self, request_id: &str) -> ChatResult<(Arc<Signer>, Vec<Node>)> {
        match self.lane.held(request_id) {
            Some((signer, node)) => Ok((signer, vec![node])),
            None => Ok((self.swept_signer().await?, self.nodes.order())),
        }
    }

    pub(super) async fn swept_signer(&self) -> ChatResult<Arc<Signer>> {
        let vault = self.vault.clone();
        self.rt
            .spawn_blocking(move || vault.sweep())
            .await
            .map_err(|_| ChatError::Keychain)??;
        let store: Arc<dyn KeyStore> = self.vault.clone();
        self.lane.signer(store).await
    }

    fn note_checking(&self, on: bool) {
        let solving = if on {
            self.solving.fetch_add(1, Ordering::SeqCst) + 1
        } else {
            self.solving.fetch_sub(1, Ordering::SeqCst) - 1
        };
        self.status.update(|status| status.checking = solving > 0);
    }
}
