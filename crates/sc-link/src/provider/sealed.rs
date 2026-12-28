use std::sync::Weak;
use std::time::Duration;

use sc_chat::{LoginPoll, LoginState};

use super::fail::fail_kind;
use super::view::ProviderPhase;
use super::{Inner, ProviderAuth};
use crate::login::LoginErrorKind;

const POLL_INTERVAL: Duration = Duration::from_millis(1200);
const MAX_POLLS: usize = 300;
const CALLBACK_SLOW_POLLS: usize = 50;

pub(super) async fn poll_sealed(weak: Weak<Inner>, turn: u64, id: String, mode: String) {
    for polls in 0..MAX_POLLS {
        tokio::time::sleep(POLL_INTERVAL).await;
        let Some(handle) = weak.upgrade().map(ProviderAuth) else {
            return;
        };
        if !handle.current(turn) {
            return;
        }
        let Some(poll) = handle.0.ctx.channel.provider_poll(&id).await else {
            continue;
        };
        match poll.status {
            LoginState::Pending => {
                if polls >= CALLBACK_SLOW_POLLS {
                    handle.change(turn, |view| view.callback_slow = true);
                }
            }
            LoginState::Completed => {
                finish(&handle, turn, poll, &mode).await;
                return;
            }
            LoginState::Failed => {
                handle.change(turn, |view| {
                    fail_kind(view, LoginErrorKind::Failed, poll.error)
                });
                return;
            }
            LoginState::Expired => {
                handle.change(turn, |view| {
                    fail_kind(view, LoginErrorKind::Expired, poll.error)
                });
                return;
            }
        }
    }
    if let Some(handle) = weak.upgrade().map(ProviderAuth) {
        handle.change(turn, |view| fail_kind(view, LoginErrorKind::Expired, None));
    }
}

async fn finish(handle: &ProviderAuth, turn: u64, poll: LoginPoll, mode: &str) {
    let token = poll.session_id.as_deref().filter(|token| !token.is_empty());
    match token {
        Some(token) => {
            if let Err(error) = handle.0.ctx.auth.set_session(token).await {
                let message = Some(error.to_string());
                handle.change(turn, |view| {
                    fail_kind(view, LoginErrorKind::Failed, message)
                });
                return;
            }
        }
        None if mode == "relogin" => {
            handle.change(turn, |view| fail_kind(view, LoginErrorKind::Failed, None));
            return;
        }
        None => {}
    }
    let _ = handle.0.ctx.auth.refresh_account().await;
    handle.change(turn, |view| {
        view.phase = ProviderPhase::Done;
        view.error = None;
        view.login_error = None;
    });
}
