use std::sync::{Arc, Mutex, Weak};

use sc_app::Slice;
use sc_chat::{LinkCreated, LinkPoll, LinkState};

use super::matrix::{matrix_of, payload_of};
use super::view::{QrError, QrErrorKind, QrMode, QrStatus, QrView};
use crate::ctx::{Ctx, locked, publish};
use crate::fail::Fail;

const POLL_MS: u64 = 2_000;

#[derive(Clone)]
pub struct Qr(Arc<Inner>);

struct Inner {
    ctx: Ctx,
    slice: Slice<QrView>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    turn: u64,
    view: QrView,
}

enum Next {
    Renew,
    Stop,
}

impl Qr {
    pub(crate) fn new(ctx: Ctx, slice: Slice<QrView>) -> Self {
        Self(Arc::new(Inner {
            ctx,
            slice,
            state: Mutex::default(),
        }))
    }

    pub fn start(&self, mode: QrMode, plain: bool) {
        let turn = self.begin(|view| {
            *view = QrView {
                status: QrStatus::Creating,
                mode: Some(mode),
                ..QrView::default()
            };
        });
        let weak = Arc::downgrade(&self.0);
        let clock = self.0.ctx.clock.clone();
        let channel = self.0.ctx.channel.clone();
        self.0.ctx.runtime.spawn(async move {
            run_qr(weak, clock, channel, turn, mode, plain).await;
        });
    }

    pub fn stop(&self) {
        self.begin(|view| *view = QrView::default());
        self.0.ctx.channel.cancel();
    }

    pub fn view(&self) -> QrView {
        self.0.slice.get()
    }

    async fn claimed(&self, turn: u64, mode: QrMode, polled: LinkPoll) {
        if mode == QrMode::Push {
            self.change(turn, |view| view.status = QrStatus::Claimed);
            return;
        }
        let Some(session) = polled.session_id else {
            self.fail(turn, QrErrorKind::Failed, None, None);
            return;
        };
        match self.0.ctx.auth.set_session(&session).await {
            Ok(()) => {
                self.change(turn, |view| view.status = QrStatus::Claimed);
            }
            Err(error) => {
                tracing::warn!(code = %error.code, "the linked session was not kept");
                self.fail(turn, QrErrorKind::Failed, None, None);
            }
        }
    }

    fn show(&self, turn: u64, mode: QrMode, created: &LinkCreated) -> bool {
        let payload = payload_of(&created.claim_token, mode);
        let matrix = matrix_of(&payload);
        let expires = created.expires_at.max(0) as u64;
        self.change(turn, |view| {
            *view = QrView {
                status: QrStatus::Pending,
                mode: Some(mode),
                matrix,
                payload: Some(payload),
                expires_at: Some(expires),
                ..QrView::default()
            };
        })
    }

    fn renewing(&self, turn: u64, mode: QrMode) -> bool {
        self.change(turn, |view| {
            *view = QrView {
                status: QrStatus::Creating,
                mode: Some(mode),
                ..QrView::default()
            };
        })
    }

    fn refuse(&self, turn: u64, mode: QrMode, fail: Fail) {
        match fail {
            Fail::Keychain(reason) => {
                self.change(turn, |view| {
                    *view = QrView {
                        status: QrStatus::Keychain,
                        mode: Some(mode),
                        keychain: Some(reason),
                        ..QrView::default()
                    };
                });
            }
            Fail::Limited(retry) => self.fail(turn, QrErrorKind::Limited, None, retry),
            Fail::Unreachable => self.fail(turn, QrErrorKind::Unreachable, None, None),
            Fail::Rejected { status, .. }
                if mode == QrMode::Push && [400, 401, 409].contains(&status) =>
            {
                self.fail(turn, QrErrorKind::SignInRequired, None, None);
            }
            Fail::Rejected { message, .. } => {
                self.fail(turn, QrErrorKind::Failed, Some(message), None);
            }
            Fail::Disabled => self.fail(turn, QrErrorKind::Failed, None, None),
        }
    }

    fn fail(&self, turn: u64, kind: QrErrorKind, message: Option<String>, retry: Option<u32>) {
        self.change(turn, |view| {
            view.status = QrStatus::Failed;
            view.payload = None;
            view.matrix = None;
            view.expires_at = None;
            view.keychain = None;
            view.error = Some(QrError {
                kind,
                message: message.filter(|text| !text.is_empty()),
                retry_after_s: retry,
            });
        });
    }

    fn current(&self, turn: u64) -> bool {
        locked(&self.0.state).turn == turn
    }

    fn begin(&self, change: impl FnOnce(&mut QrView)) -> u64 {
        let mut state = locked(&self.0.state);
        state.turn += 1;
        change(&mut state.view);
        publish(&self.0.slice, &state.view);
        state.turn
    }

    fn change(&self, turn: u64, change: impl FnOnce(&mut QrView)) -> bool {
        let mut state = locked(&self.0.state);
        if state.turn != turn {
            return false;
        }
        change(&mut state.view);
        publish(&self.0.slice, &state.view);
        true
    }
}

async fn run_qr(
    weak: Weak<Inner>,
    clock: Arc<dyn crate::clock::Clock>,
    channel: crate::channel::Channel,
    turn: u64,
    mode: QrMode,
    plain: bool,
) {
    loop {
        let created = channel.link_create(mode, plain).await;
        let Some(qr) = weak.upgrade().map(Qr) else {
            return;
        };
        let (created, sealed) = match created {
            Ok(created) => created,
            Err(fail) => {
                qr.refuse(turn, mode, fail);
                return;
            }
        };
        if !qr.show(turn, mode, &created) {
            return;
        }
        drop(qr);
        match watch_qr(&weak, &clock, &channel, turn, mode, &created, sealed).await {
            Next::Renew => {
                let Some(qr) = weak.upgrade().map(Qr) else {
                    return;
                };
                tracing::info!("the link code ran out, making a new one");
                if !qr.renewing(turn, mode) {
                    return;
                }
            }
            Next::Stop => return,
        }
    }
}

async fn watch_qr(
    weak: &Weak<Inner>,
    clock: &Arc<dyn crate::clock::Clock>,
    channel: &crate::channel::Channel,
    turn: u64,
    mode: QrMode,
    created: &LinkCreated,
    sealed: bool,
) -> Next {
    let expires = created.expires_at.max(0) as u64;
    loop {
        clock.sleep(POLL_MS).await;
        let Some(qr) = weak.upgrade().map(Qr) else {
            return Next::Stop;
        };
        if !qr.current(turn) {
            return Next::Stop;
        }
        drop(qr);
        if clock.now_ms() >= expires {
            return Next::Renew;
        }
        let Some(polled) = channel.link_poll(&created.link_request_id, sealed).await else {
            continue;
        };
        let Some(qr) = weak.upgrade().map(Qr) else {
            return Next::Stop;
        };
        if !qr.current(turn) {
            return Next::Stop;
        }
        match polled.status {
            LinkState::Pending => {}
            LinkState::Expired => return Next::Renew,
            LinkState::Failed => {
                qr.fail(turn, QrErrorKind::Failed, polled.error, None);
                return Next::Stop;
            }
            LinkState::Claimed => {
                qr.claimed(turn, mode, polled).await;
                return Next::Stop;
            }
        }
    }
}
