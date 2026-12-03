use std::sync::{Arc, Weak};

use sc_chat::{LoginPoll, LoginState};
use tokio::sync::Notify;

use super::view::{LoginError, LoginErrorKind, LoginPhase, LoginStart};
use super::{Inner, Login};
use crate::channel::{Channel, Way};
use crate::clock::Clock;
use crate::fail::Fail;

const POLL_MS: u64 = 700;
const STALLED_POLL_MS: u64 = 5_000;
const UNREACHABLE_AFTER_MS: u64 = 15_000;
const CALLBACK_HINT_AFTER_MS: u64 = 60_000;
const LOGIN_TTL_MS: u64 = 15 * 60_000;

pub(super) async fn run_login(
    weak: Weak<Inner>,
    clock: Arc<dyn Clock>,
    channel: Channel,
    resume: Arc<Notify>,
    turn: u64,
    args: LoginStart,
) {
    let logged_in = match weak.upgrade() {
        Some(inner) => inner.ctx.auth.logged_in(),
        None => return,
    };
    let way = Way {
        plain: args.plain,
        sealed_only: args.sealed_only,
    };
    let begun = channel.login_begin(logged_in, way).await;
    let (id, sealed, started) = {
        let Some(login) = weak.upgrade().map(Login) else {
            return;
        };
        let (begun, sealed) = match begun {
            Ok(begun) => begun,
            Err(fail) => {
                login.refuse(turn, fail);
                return;
            }
        };
        let opened = login.0.ctx.opener.open_url(&begun.url);
        if let Err(error) = &opened {
            tracing::info!(%error, "the browser did not open the login page");
        }
        let started = clock.now_ms();
        let shown = login.change(turn, |view| {
            view.phase = LoginPhase::Waiting;
            view.url = Some(begun.url.clone());
            view.browser_failed = opened.is_err();
            view.sealed = sealed;
        });
        if !shown {
            return;
        }
        (begun.login_request_id, sealed, started)
    };
    poll_login(
        weak,
        clock,
        channel,
        resume,
        PollTarget {
            turn,
            id: &id,
            sealed,
            started,
        },
    )
    .await;
}

struct PollTarget<'a> {
    turn: u64,
    id: &'a str,
    sealed: bool,
    started: u64,
}

async fn poll_login(
    weak: Weak<Inner>,
    clock: Arc<dyn Clock>,
    channel: Channel,
    resume: Arc<Notify>,
    target: PollTarget<'_>,
) {
    let PollTarget {
        turn,
        id,
        sealed,
        started,
    } = target;
    let mut failing_since: Option<u64> = None;
    let mut stalled = false;
    let mut redirect: Option<String> = None;
    loop {
        let pause = if stalled { STALLED_POLL_MS } else { POLL_MS };
        tokio::select! {
            () = clock.sleep(pause) => {}
            () = resume.notified() => {
                stalled = false;
                failing_since = None;
            }
        }
        let Some(login) = weak.upgrade().map(Login) else {
            return;
        };
        if !login.current(turn) {
            return;
        }
        let now = clock.now_ms();
        if now - started > LOGIN_TTL_MS {
            login.fail(turn, LoginError::of(LoginErrorKind::Expired));
            return;
        }
        drop(login);
        let polled = channel.login_poll(id, sealed).await;
        let Some(login) = weak.upgrade().map(Login) else {
            return;
        };
        if !login.current(turn) {
            return;
        }
        let Some(polled) = polled else {
            let since = *failing_since.get_or_insert(now);
            if !stalled && now - since >= UNREACHABLE_AFTER_MS {
                stalled = true;
                tracing::info!("login status is unreachable, polling goes on slowly");
                login.change(turn, |view| {
                    view.phase = LoginPhase::Stalled;
                    view.error = Some(LoginError::of(LoginErrorKind::Unreachable));
                });
            }
            continue;
        };
        failing_since = None;
        if stalled {
            stalled = false;
            login.change(turn, |view| {
                view.phase = LoginPhase::Waiting;
                view.error = None;
            });
        }
        match polled.status {
            LoginState::Completed => {
                login.complete(turn, polled).await;
                return;
            }
            LoginState::Failed | LoginState::Expired => {
                let kind = match polled.status {
                    LoginState::Expired => LoginErrorKind::Expired,
                    _ => LoginErrorKind::Failed,
                };
                let error = LoginError {
                    message: polled.error.filter(|text| !text.is_empty()),
                    ..LoginError::of(kind)
                };
                login.fail(turn, error);
                return;
            }
            LoginState::Pending => {
                let slow = now - started >= CALLBACK_HINT_AFTER_MS;
                let moved = polled.redirect_url.is_some() && polled.redirect_url != redirect;
                if moved {
                    redirect.clone_from(&polled.redirect_url);
                }
                login.change(turn, |view| {
                    if moved {
                        view.url.clone_from(&polled.redirect_url);
                        view.stage = None;
                        view.callback_slow = false;
                        return;
                    }
                    view.stage = polled.step.map(Into::into).or(view.stage);
                    view.callback_slow = polled.step.is_none() && slow;
                });
            }
        }
    }
}

impl Login {
    async fn complete(&self, turn: u64, polled: LoginPoll) {
        let failed = |message: Option<String>| LoginError {
            message,
            ..LoginError::of(LoginErrorKind::Failed)
        };
        let Some(session) = polled.session_id else {
            self.fail(turn, failed(polled.error.filter(|text| !text.is_empty())));
            return;
        };
        if let Err(error) = self.0.ctx.auth.set_session(&session).await {
            tracing::warn!(code = %error.code, "the login session was not kept");
            self.fail(turn, failed(None));
            return;
        }
        tracing::info!("login completed");
        self.change(turn, |view| {
            *view = super::view::LoginView {
                phase: LoginPhase::Done,
                ..Default::default()
            };
        });
    }

    fn refuse(&self, turn: u64, fail: Fail) {
        let error = match fail {
            Fail::Keychain(reason) => {
                self.change(turn, |view| {
                    view.phase = LoginPhase::Keychain;
                    view.keychain = Some(reason);
                });
                return;
            }
            Fail::Limited(retry) => LoginError {
                kind: LoginErrorKind::Limited,
                message: None,
                retry_after_s: retry,
            },
            Fail::Unreachable | Fail::Disabled => LoginError::of(LoginErrorKind::Unreachable),
            Fail::Rejected { message, .. } => LoginError {
                message: Some(message).filter(|text| !text.is_empty()),
                ..LoginError::of(LoginErrorKind::Failed)
            },
        };
        tracing::info!(kind = ?error.kind, "login did not start");
        self.fail(turn, error);
    }

    fn fail(&self, turn: u64, error: LoginError) {
        self.change(turn, |view| {
            *view = super::view::LoginView {
                phase: LoginPhase::Failed,
                error: Some(error),
                ..Default::default()
            };
        });
    }
}
