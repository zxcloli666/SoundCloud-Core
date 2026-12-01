use sc_chat::{ChatError, LoginPoll, LoginState, LoginStep, LoginTarget, Millis};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::chat::Chat;

const POLL_MS: u64 = 700;
const STALLED_POLL_MS: u64 = 5_000;
const UNREACHABLE_AFTER_MS: Millis = 15_000;
const CALLBACK_HINT_AFTER_MS: Millis = 60_000;
const LOGIN_TTL_MS: Millis = 15 * 60_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatLoginState {
    #[default]
    Idle,
    Opening,
    Waiting,
    Done,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatLoginFailure {
    Failed,
    Expired,
    Unreachable,
    Limited,
    Disabled,
    Keychain,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatLoginError {
    pub kind: ChatLoginFailure,
    pub retry_after_s: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatLogin {
    pub state: ChatLoginState,
    pub step: Option<LoginStep>,
    pub url: Option<String>,
    pub error: Option<ChatLoginError>,
    pub browser_failed: bool,
    pub callback_slow: bool,
}

struct Poll {
    id: String,
    turn: u64,
    started: Millis,
    failing_since: Option<Millis>,
    redirect: Option<String>,
}

impl Chat {
    pub(crate) fn login_begin(&self) {
        let turn = {
            let mut state = self.state();
            state.login_turn += 1;
            state.login = ChatLogin {
                state: ChatLoginState::Opening,
                ..ChatLogin::default()
            };
            state.login_turn
        };
        self.0.runtime.cancel_login();
        self.republish();
        let chat = self.clone();
        self.0
            .handle
            .spawn(async move { chat.login_run(turn).await });
    }

    pub(crate) fn login_cancel(&self) {
        {
            let mut state = self.state();
            state.login_turn += 1;
            state.login = ChatLogin::default();
        }
        self.0.runtime.cancel_login();
        self.republish();
    }

    async fn login_run(&self, turn: u64) {
        let target = match self.0.token.borrow().is_some() {
            true => LoginTarget::Current,
            false => LoginTarget::Fresh,
        };
        let begun = match self.0.runtime.login_begin(target).await {
            Ok(begun) => begun,
            Err(error) => {
                tracing::info!(%error, "chat login did not start");
                self.login_set(turn, |login| fail(login, failure_of(&error)));
                return;
            }
        };
        let opened = self.0.opener.open_url(&begun.url);
        if let Err(error) = &opened {
            tracing::info!(%error, "the browser did not open the chat login page");
        }
        let url = begun.url;
        let waiting = self.login_set(turn, |login| {
            login.state = ChatLoginState::Waiting;
            login.url = Some(url);
            login.browser_failed = opened.is_err();
        });
        if !waiting {
            return;
        }
        let mut poll = Poll {
            id: begun.login_request_id,
            turn,
            started: self.0.clock.now_ms(),
            failing_since: None,
            redirect: None,
        };
        let mut stalled = false;
        loop {
            let pause = if stalled { STALLED_POLL_MS } else { POLL_MS };
            self.0.clock.sleep(pause).await;
            match self.login_tick(&mut poll).await {
                Some(next) => stalled = next,
                None => return,
            }
        }
    }

    async fn login_tick(&self, poll: &mut Poll) -> Option<bool> {
        if !self.login_current(poll.turn) {
            return None;
        }
        let now = self.0.clock.now_ms();
        if now - poll.started > LOGIN_TTL_MS {
            self.login_set(poll.turn, |login| {
                fail(login, plain(ChatLoginFailure::Expired))
            });
            return None;
        }
        let polled = self.0.runtime.login_poll(&poll.id).await;
        if !self.login_current(poll.turn) {
            return None;
        }
        let polled = match polled {
            Ok(polled) => polled,
            Err(_) => {
                let since = *poll.failing_since.get_or_insert(now);
                let stalled = now - since >= UNREACHABLE_AFTER_MS;
                if stalled {
                    self.login_set(poll.turn, |login| {
                        login.error = Some(plain(ChatLoginFailure::Unreachable));
                    });
                }
                return Some(stalled);
            }
        };
        poll.failing_since = None;
        match polled.status {
            LoginState::Completed => {
                self.login_done(poll.turn, polled).await;
                None
            }
            LoginState::Failed => {
                self.login_set(poll.turn, |login| {
                    fail(login, plain(ChatLoginFailure::Failed))
                });
                None
            }
            LoginState::Expired => {
                self.login_set(poll.turn, |login| {
                    fail(login, plain(ChatLoginFailure::Expired))
                });
                None
            }
            LoginState::Pending => {
                let slow = now - poll.started >= CALLBACK_HINT_AFTER_MS;
                let moved = polled.redirect_url.is_some() && polled.redirect_url != poll.redirect;
                if moved {
                    poll.redirect.clone_from(&polled.redirect_url);
                }
                self.login_set(poll.turn, |login| {
                    login.error = None;
                    if moved {
                        login.url.clone_from(&polled.redirect_url);
                        login.step = None;
                        login.callback_slow = false;
                    } else {
                        login.step = polled.step.or(login.step);
                        login.callback_slow = login.step.is_none() && slow;
                    }
                });
                Some(false)
            }
        }
    }

    async fn login_done(&self, turn: u64, polled: LoginPoll) {
        let Some(session) = polled.session_id else {
            self.login_set(turn, |login| fail(login, plain(ChatLoginFailure::Failed)));
            return;
        };
        if let Err(error) = self.0.auth.set_session(&session).await {
            tracing::warn!(code = %error.code, "the chat login session was not kept");
            self.login_set(turn, |login| fail(login, plain(ChatLoginFailure::Failed)));
            return;
        }
        tracing::info!("chat login completed");
        self.login_set(turn, |login| {
            *login = ChatLogin {
                state: ChatLoginState::Done,
                ..ChatLogin::default()
            };
        });
    }

    fn login_current(&self, turn: u64) -> bool {
        self.state().login_turn == turn
    }

    fn login_set(&self, turn: u64, change: impl FnOnce(&mut ChatLogin)) -> bool {
        {
            let mut state = self.state();
            if state.login_turn != turn {
                return false;
            }
            let before = state.login.clone();
            change(&mut state.login);
            if state.login == before {
                return true;
            }
        }
        self.republish();
        true
    }
}

fn fail(login: &mut ChatLogin, error: ChatLoginError) {
    login.state = ChatLoginState::Failed;
    login.step = None;
    login.callback_slow = false;
    login.error = Some(error);
}

fn plain(kind: ChatLoginFailure) -> ChatLoginError {
    ChatLoginError {
        kind,
        retry_after_s: None,
    }
}

fn failure_of(error: &ChatError) -> ChatLoginError {
    match error {
        ChatError::Busy { retry_ms } => ChatLoginError {
            kind: ChatLoginFailure::Limited,
            retry_after_s: Some(retry_ms.div_ceil(1_000).clamp(1, u32::MAX as u64) as u32),
        },
        ChatError::RequestLimit | ChatError::ReadLimited | ChatError::SendLimited => {
            plain(ChatLoginFailure::Limited)
        }
        ChatError::Offline | ChatError::Internal | ChatError::Protocol => {
            plain(ChatLoginFailure::Unreachable)
        }
        ChatError::Disabled => plain(ChatLoginFailure::Disabled),
        ChatError::Keychain | ChatError::KeychainDenied => plain(ChatLoginFailure::Keychain),
        _ => plain(ChatLoginFailure::Failed),
    }
}
