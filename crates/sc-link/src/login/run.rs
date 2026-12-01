use sc_chat::{LoginPoll, LoginState};

use super::Login;
use super::view::{LoginError, LoginErrorKind, LoginPhase, LoginStart};
use crate::channel::Way;
use crate::fail::Fail;

const POLL_MS: u64 = 700;
const STALLED_POLL_MS: u64 = 5_000;
const UNREACHABLE_AFTER_MS: u64 = 15_000;
const CALLBACK_HINT_AFTER_MS: u64 = 60_000;
const LOGIN_TTL_MS: u64 = 15 * 60_000;

impl Login {
    pub(super) async fn run(&self, turn: u64, args: LoginStart) {
        let ctx = &self.0.ctx;
        let way = Way {
            plain: args.plain,
            sealed_only: args.sealed_only,
        };
        let begun = ctx.channel.login_begin(ctx.auth.logged_in(), way).await;
        let (begun, sealed) = match begun {
            Ok(begun) => begun,
            Err(fail) => {
                self.refuse(turn, fail);
                return;
            }
        };
        let opened = ctx.opener.open_url(&begun.url);
        if let Err(error) = &opened {
            tracing::info!(%error, "the browser did not open the login page");
        }
        let started = ctx.clock.now_ms();
        let shown = self.change(turn, |view| {
            view.phase = LoginPhase::Waiting;
            view.url = Some(begun.url.clone());
            view.browser_failed = opened.is_err();
            view.sealed = sealed;
        });
        if !shown {
            return;
        }
        self.poll(turn, &begun.login_request_id, sealed, started)
            .await;
    }

    async fn poll(&self, turn: u64, id: &str, sealed: bool, started: u64) {
        let ctx = &self.0.ctx;
        let mut failing_since: Option<u64> = None;
        let mut stalled = false;
        let mut redirect: Option<String> = None;
        loop {
            let pause = if stalled { STALLED_POLL_MS } else { POLL_MS };
            tokio::select! {
                () = ctx.clock.sleep(pause) => {}
                () = self.0.resume.notified() => {
                    stalled = false;
                    failing_since = None;
                }
            }
            if !self.current(turn) {
                return;
            }
            let now = ctx.clock.now_ms();
            if now - started > LOGIN_TTL_MS {
                self.fail(turn, LoginError::of(LoginErrorKind::Expired));
                return;
            }
            let polled = ctx.channel.login_poll(id, sealed).await;
            if !self.current(turn) {
                return;
            }
            let Some(polled) = polled else {
                let since = *failing_since.get_or_insert(now);
                if !stalled && now - since >= UNREACHABLE_AFTER_MS {
                    stalled = true;
                    tracing::info!("login status is unreachable, polling goes on slowly");
                    self.change(turn, |view| {
                        view.phase = LoginPhase::Stalled;
                        view.error = Some(LoginError::of(LoginErrorKind::Unreachable));
                    });
                }
                continue;
            };
            failing_since = None;
            if stalled {
                stalled = false;
                self.change(turn, |view| {
                    view.phase = LoginPhase::Waiting;
                    view.error = None;
                });
            }
            match polled.status {
                LoginState::Completed => {
                    self.complete(turn, polled).await;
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
                    self.fail(turn, error);
                    return;
                }
                LoginState::Pending => {
                    let slow = now - started >= CALLBACK_HINT_AFTER_MS;
                    let moved = polled.redirect_url.is_some() && polled.redirect_url != redirect;
                    if moved {
                        redirect.clone_from(&polled.redirect_url);
                    }
                    self.change(turn, |view| {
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
