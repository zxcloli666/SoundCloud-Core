use async_trait::async_trait;
use sc_chat::{
    ChatResult, LinkClaimed, LinkCreated, LinkMode, LinkPoll, LoginBegin, LoginPoll, LoginTarget,
};
use sc_chat_runtime::Runtime;

#[async_trait]
pub trait Sealed: Send + Sync {
    async fn login_begin(&self, target: LoginTarget) -> ChatResult<LoginBegin>;

    async fn login_poll(&self, id: &str) -> ChatResult<LoginPoll>;

    async fn provider_begin(&self, provider: &str, target: LoginTarget) -> ChatResult<LoginBegin>;

    async fn provider_poll(&self, id: &str) -> ChatResult<LoginPoll>;

    async fn link_create(&self, mode: LinkMode) -> ChatResult<LinkCreated>;

    async fn link_claim(&self, mode: LinkMode, token: &str) -> ChatResult<LinkClaimed>;

    async fn link_poll(&self, id: &str) -> ChatResult<LinkPoll>;

    fn cancel(&self);
}

#[async_trait]
impl Sealed for Runtime {
    async fn login_begin(&self, target: LoginTarget) -> ChatResult<LoginBegin> {
        Runtime::login_begin(self, target).await
    }

    async fn login_poll(&self, id: &str) -> ChatResult<LoginPoll> {
        Runtime::login_poll(self, id).await
    }

    async fn provider_begin(&self, provider: &str, target: LoginTarget) -> ChatResult<LoginBegin> {
        Runtime::provider_begin(self, provider, target).await
    }

    async fn provider_poll(&self, id: &str) -> ChatResult<LoginPoll> {
        Runtime::provider_poll(self, id).await
    }

    async fn link_create(&self, mode: LinkMode) -> ChatResult<LinkCreated> {
        Runtime::link_create(self, mode).await
    }

    async fn link_claim(&self, mode: LinkMode, token: &str) -> ChatResult<LinkClaimed> {
        Runtime::link_claim(self, mode, token).await
    }

    async fn link_poll(&self, id: &str) -> ChatResult<LinkPoll> {
        Runtime::link_poll(self, id).await
    }

    fn cancel(&self) {
        self.cancel_login();
    }
}
