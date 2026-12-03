mod run;
mod view;

use std::sync::{Arc, Mutex};

use sc_app::Slice;
use tokio::sync::Notify;

use crate::ctx::{Ctx, locked, publish};

pub use view::{LoginError, LoginErrorKind, LoginPhase, LoginStage, LoginStart, LoginView};

#[derive(Clone)]
pub struct Login(Arc<Inner>);

pub(super) struct Inner {
    pub(super) ctx: Ctx,
    slice: Slice<LoginView>,
    state: Mutex<State>,
    pub(super) resume: Arc<Notify>,
}

#[derive(Default)]
struct State {
    turn: u64,
    last: LoginStart,
    view: LoginView,
}

impl Login {
    pub(crate) fn new(ctx: Ctx, slice: Slice<LoginView>) -> Self {
        Self(Arc::new(Inner {
            ctx,
            slice,
            state: Mutex::default(),
            resume: Arc::new(Notify::new()),
        }))
    }

    pub fn start(&self, args: LoginStart) {
        let turn = {
            let mut state = locked(&self.0.state);
            state.turn += 1;
            state.last = args;
            state.view = LoginView {
                phase: LoginPhase::Starting,
                ..LoginView::default()
            };
            self.show(&state);
            state.turn
        };
        self.0.ctx.channel.cancel();
        let weak = Arc::downgrade(&self.0);
        let clock = self.0.ctx.clock.clone();
        let channel = self.0.ctx.channel.clone();
        let resume = self.0.resume.clone();
        self.0.ctx.runtime.spawn(async move {
            run::run_login(weak, clock, channel, resume, turn, args).await;
        });
    }

    pub fn retry(&self) {
        let last = {
            let mut state = locked(&self.0.state);
            if matches!(state.view.phase, LoginPhase::Waiting | LoginPhase::Stalled) {
                state.view.phase = LoginPhase::Waiting;
                state.view.error = None;
                self.show(&state);
                drop(state);
                self.0.resume.notify_one();
                return;
            }
            state.last
        };
        self.start(last);
    }

    pub fn cancel(&self) {
        {
            let mut state = locked(&self.0.state);
            state.turn += 1;
            state.view = LoginView::default();
            self.show(&state);
        }
        self.0.ctx.channel.cancel();
        self.0.resume.notify_waiters();
    }

    pub fn reopen(&self) {
        let Some(url) = self.view().url else {
            return;
        };
        if let Err(error) = self.0.ctx.opener.open_url(&url) {
            tracing::info!(%error, "the browser did not reopen the login page");
            self.change_any(|view| view.browser_failed = true);
        }
    }

    pub fn view(&self) -> LoginView {
        self.0.slice.get()
    }

    fn current(&self, turn: u64) -> bool {
        locked(&self.0.state).turn == turn
    }

    fn change(&self, turn: u64, change: impl FnOnce(&mut LoginView)) -> bool {
        let mut state = locked(&self.0.state);
        if state.turn != turn {
            return false;
        }
        change(&mut state.view);
        self.show(&state);
        true
    }

    fn change_any(&self, change: impl FnOnce(&mut LoginView)) {
        let mut state = locked(&self.0.state);
        change(&mut state.view);
        self.show(&state);
    }

    fn show(&self, state: &State) {
        publish(&self.0.slice, &state.view);
        self.0.ctx.auth.set_oauth_active(state.view.oauth_active());
    }
}
