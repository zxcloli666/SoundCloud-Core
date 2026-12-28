use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use sc_chat::{
    ChatError, ChatResult, LinkClaimed, LinkCreated, LinkMode, LinkPoll, LoginBegin, LoginPoll,
    LoginTarget,
};
use sc_link::Sealed;

#[derive(Default)]
pub struct FakeSealed {
    pub begins: Mutex<VecDeque<ChatResult<LoginBegin>>>,
    pub login_polls: Mutex<VecDeque<ChatResult<LoginPoll>>>,
    pub provider_begins: Mutex<VecDeque<ChatResult<LoginBegin>>>,
    pub provider_polls: Mutex<VecDeque<ChatResult<LoginPoll>>>,
    pub providers: Mutex<Vec<(String, LoginTarget)>>,
    pub creates: Mutex<VecDeque<ChatResult<LinkCreated>>>,
    pub claims: Mutex<VecDeque<ChatResult<LinkClaimed>>>,
    pub link_polls: Mutex<VecDeque<ChatResult<LinkPoll>>>,
    pub targets: Mutex<Vec<LoginTarget>>,
    pub cancelled: AtomicUsize,
}

fn next<T: Clone>(queue: &Mutex<VecDeque<ChatResult<T>>>) -> ChatResult<T> {
    let mut queue = queue.lock().unwrap();
    if queue.len() > 1 {
        return queue.pop_front().unwrap();
    }
    queue.front().cloned().unwrap_or(Err(ChatError::Offline))
}

#[async_trait]
impl Sealed for FakeSealed {
    async fn login_begin(&self, target: LoginTarget) -> ChatResult<LoginBegin> {
        self.targets.lock().unwrap().push(target);
        next(&self.begins)
    }

    async fn login_poll(&self, _id: &str) -> ChatResult<LoginPoll> {
        next(&self.login_polls)
    }

    async fn provider_begin(&self, provider: &str, target: LoginTarget) -> ChatResult<LoginBegin> {
        self.providers
            .lock()
            .unwrap()
            .push((provider.to_owned(), target));
        next(&self.provider_begins)
    }

    async fn provider_poll(&self, _id: &str) -> ChatResult<LoginPoll> {
        next(&self.provider_polls)
    }

    async fn link_create(&self, _mode: LinkMode) -> ChatResult<LinkCreated> {
        next(&self.creates)
    }

    async fn link_claim(&self, _mode: LinkMode, _token: &str) -> ChatResult<LinkClaimed> {
        next(&self.claims)
    }

    async fn link_poll(&self, _id: &str) -> ChatResult<LinkPoll> {
        next(&self.link_polls)
    }

    fn cancel(&self) {
        self.cancelled.fetch_add(1, Ordering::SeqCst);
    }
}

impl FakeSealed {
    pub fn cancels(&self) -> usize {
        self.cancelled.load(Ordering::SeqCst)
    }
}
