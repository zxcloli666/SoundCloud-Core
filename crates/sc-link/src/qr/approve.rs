use std::sync::{Arc, Mutex};

use sc_app::Slice;

use super::view::{ApproveError, ApproveErrorKind, ApproveStatus, ApproveView, QrMode};
use crate::ctx::{Ctx, locked, publish};
use crate::fail::Fail;
use crate::intent::{LinkIntent, parse_intent};

#[derive(Clone)]
pub struct Approve(Arc<Inner>);

struct Inner {
    ctx: Ctx,
    slice: Slice<ApproveView>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    turn: u64,
    view: ApproveView,
    staged: Option<(String, QrMode)>,
}

impl Approve {
    pub(crate) fn new(ctx: Ctx, slice: Slice<ApproveView>) -> Self {
        Self(Arc::new(Inner {
            ctx,
            slice,
            state: Mutex::default(),
        }))
    }

    pub fn scan(&self, text: &str) {
        match parse_intent(text) {
            Ok(LinkIntent::Qr { token, mode }) => self.stage(token, mode),
            _ => self.refuse(ApproveErrorKind::Invalid),
        }
    }

    pub(crate) fn stage(&self, token: String, mode: QrMode) {
        let auth = &self.0.ctx.auth;
        let signed_in = auth.logged_in();
        if mode == QrMode::Pull && !signed_in {
            self.refuse(ApproveErrorKind::SignInRequired);
            return;
        }
        let account = match mode {
            QrMode::Pull => auth.session().user.map(|profile| profile.user.username),
            QrMode::Push => None,
        };
        let mut state = locked(&self.0.state);
        state.turn += 1;
        state.staged = Some((token, mode));
        state.view = ApproveView {
            status: ApproveStatus::Ready,
            mode: Some(mode),
            account,
            replaces: mode == QrMode::Push && signed_in,
            error: None,
        };
        publish(&self.0.slice, &state.view);
    }

    pub async fn confirm(&self) {
        let (turn, token, mode) = {
            let mut state = locked(&self.0.state);
            let Some((token, mode)) = state.staged.clone() else {
                return;
            };
            if state.view.status != ApproveStatus::Ready {
                return;
            }
            state.view.status = ApproveStatus::Working;
            state.view.error = None;
            publish(&self.0.slice, &state.view);
            (state.turn, token, mode)
        };
        let claimed = self.0.ctx.channel.link_claim(mode, &token).await;
        let result = match claimed {
            Ok(claimed) if mode == QrMode::Push => self
                .0
                .ctx
                .auth
                .set_session(&claimed.session_id)
                .await
                .map_err(|error| {
                    tracing::warn!(code = %error.code, "the claimed session was not kept");
                    Fail::Rejected {
                        status: 0,
                        message: String::new(),
                    }
                }),
            Ok(_) => Ok(()),
            Err(fail) => Err(fail),
        };
        let mut state = locked(&self.0.state);
        if state.turn != turn {
            return;
        }
        state.staged = None;
        match result {
            Ok(()) => {
                tracing::info!("a link code was approved");
                state.view.status = ApproveStatus::Done;
            }
            Err(fail) => {
                state.view.status = ApproveStatus::Failed;
                state.view.error = Some(error_of(fail));
            }
        }
        publish(&self.0.slice, &state.view);
    }

    pub fn cancel(&self) {
        let mut state = locked(&self.0.state);
        state.turn += 1;
        state.staged = None;
        state.view = ApproveView::default();
        publish(&self.0.slice, &state.view);
    }

    fn refuse(&self, kind: ApproveErrorKind) {
        let mut state = locked(&self.0.state);
        state.turn += 1;
        state.staged = None;
        state.view = ApproveView {
            status: ApproveStatus::Failed,
            error: Some(ApproveError {
                kind,
                retry_after_s: None,
            }),
            ..ApproveView::default()
        };
        publish(&self.0.slice, &state.view);
    }
}

fn error_of(fail: Fail) -> ApproveError {
    let (kind, retry_after_s) = match fail {
        Fail::Rejected { status: 404, .. } => (ApproveErrorKind::Invalid, None),
        Fail::Rejected { status: 400, .. } => (ApproveErrorKind::Expired, None),
        Fail::Rejected { status: 401, .. } => (ApproveErrorKind::Reauth, None),
        Fail::Limited(retry) => (ApproveErrorKind::Limited, retry),
        Fail::Unreachable => (ApproveErrorKind::Unreachable, None),
        Fail::Rejected { .. } | Fail::Keychain(_) | Fail::Disabled => {
            (ApproveErrorKind::Failed, None)
        }
    };
    ApproveError {
        kind,
        retry_after_s,
    }
}
