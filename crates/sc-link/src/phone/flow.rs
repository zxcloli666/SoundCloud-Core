use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard};

use sc_api::Api;
use sc_app::{Event, Slice};
use sc_store::Doc;

use super::access::Mobile;
use super::stored::{Flow, Stored};
use super::view::{PhoneDone, PhonePhase, PhoneView};
use super::wire;
use crate::ctx::{Ctx, locked, publish};
use crate::inbox::Inbox;

pub(super) const TTL_MS: u64 = 15 * 60_000;

#[derive(Clone)]
pub struct Phone(pub(super) Arc<Inner>);

pub(super) struct Inner {
    pub(super) ctx: Ctx,
    pub(super) api: Api,
    pub(super) inbox: Inbox,
    pub(super) mobile: Mobile,
    slice: Slice<PhoneView>,
    done: Event<PhoneDone>,
    doc: Doc<Stored>,
    state: Mutex<State>,
}

#[derive(Default)]
pub(super) struct State {
    pub attempt: u64,
    pub polling: u64,
    pub view: PhoneView,
    pub live: Option<Live>,
    pub seen: HashSet<String>,
}

#[derive(Clone)]
pub(super) struct Live {
    pub id: String,
    pub url: Option<String>,
    pub started_at: u64,
}

impl Phone {
    pub(crate) fn new(
        ctx: Ctx,
        api: Api,
        inbox: Inbox,
        mobile: Mobile,
        slice: Slice<PhoneView>,
        done: Event<PhoneDone>,
        doc: Doc<Stored>,
    ) -> Self {
        Self(Arc::new(Inner {
            ctx,
            api,
            inbox,
            mobile,
            slice,
            done,
            doc,
            state: Mutex::default(),
        }))
    }

    pub fn view(&self) -> PhoneView {
        self.0.slice.get()
    }

    pub async fn start(&self) {
        let attempt = self.reset(|view| {
            *view = PhoneView {
                active: true,
                dialog_open: view.dialog_open,
                ..PhoneView::default()
            };
        });
        let ctx = &self.0.ctx;
        self.0.inbox.take_auth(ctx.clock.now_ms());
        let started = match wire::begin(&self.0.api).await {
            Ok(started) => started,
            Err(error) => {
                if self.attempt() == attempt {
                    tracing::info!(%error, "the phone link did not start");
                    self.move_to(PhonePhase::Failed);
                }
                return;
            }
        };
        if self.attempt() != attempt {
            return;
        }
        let at = ctx.clock.now_ms();
        let flow = Flow {
            id: started.id.clone(),
            started_at: at,
        };
        self.0.doc.set(Stored { flow: Some(flow) });
        {
            let mut state = self.state();
            state.live = Some(Live {
                id: started.id,
                url: Some(started.url.clone()),
                started_at: at,
            });
            state.view.phase = PhonePhase::Waiting;
            state.view.account = Some(started.account);
            state.view.minutes = minutes_left(at, at);
            state.view.can_reopen = true;
            self.show(&state);
        }
        if let Err(error) = ctx.opener.open_url(&started.url) {
            tracing::info!(%error, "the browser did not open the phone link page");
            self.edit(attempt, |view| view.browser_failed = true);
        }
        self.poll(attempt);
        if let Some(callback) = self.0.inbox.take_auth(at) {
            self.receive(callback).await;
        }
    }

    pub async fn resume(&self) {
        let Some(flow) = self.0.doc.read(|stored| stored.flow.clone()) else {
            return;
        };
        let now = self.0.ctx.clock.now_ms();
        if self.state().live.is_some() {
            return;
        }
        if now.saturating_sub(flow.started_at) > TTL_MS {
            self.clear_stored();
            return;
        }
        let attempt = {
            let mut state = self.state();
            state.live = Some(Live {
                id: flow.id,
                url: None,
                started_at: flow.started_at,
            });
            state.view = PhoneView {
                active: true,
                dialog_open: state.view.dialog_open,
                phase: PhonePhase::Waiting,
                minutes: minutes_left(flow.started_at, now),
                ..PhoneView::default()
            };
            self.show(&state);
            state.attempt
        };
        self.poll(attempt);
        if let Some(callback) = self.0.inbox.take_auth(now) {
            self.receive(callback).await;
        }
    }

    pub async fn open_dialog(&self) {
        let start = {
            let mut state = self.state();
            state.view.dialog_open = true;
            self.show(&state);
            !state.view.active
        };
        if start {
            self.start().await;
        }
    }

    pub fn close_dialog(&self) {
        let mut state = self.state();
        state.view.dialog_open = false;
        let dismiss = state.view.phase.is_final() && state.view.active;
        self.show(&state);
        drop(state);
        if dismiss {
            self.dismiss();
        }
    }

    pub fn reopen(&self) {
        let Some(url) = self.state().live.as_ref().and_then(|live| live.url.clone()) else {
            return;
        };
        if self.0.ctx.opener.open_url(&url).is_err() {
            let attempt = self.attempt();
            self.edit(attempt, |view| view.browser_failed = true);
        }
    }

    pub fn clear_paste_error(&self) {
        let mut state = self.state();
        state.view.paste_invalid = false;
        self.show(&state);
    }

    pub(super) fn dismiss(&self) {
        let mut state = self.state();
        state.attempt += 1;
        state.polling += 1;
        state.live = None;
        state.seen.clear();
        state.view = PhoneView {
            dialog_open: state.view.dialog_open,
            ..PhoneView::default()
        };
        self.show(&state);
    }

    pub(crate) fn wants_callback(&self) -> bool {
        let state = self.state();
        state.live.is_some() && state.view.phase == PhonePhase::Waiting
    }

    pub(super) fn move_to(&self, next: PhonePhase) {
        if !next.is_final() {
            let mut state = self.state();
            state.view.step = state.view.step.max(next.step());
            state.view.phase = next;
            self.show(&state);
            return;
        }
        let dialog_open = {
            let mut state = self.state();
            state.view.step = state.view.step.max(next.step());
            state.view.phase = next;
            state.polling += 1;
            self.show(&state);
            state.view.dialog_open
        };
        self.clear_stored();
        self.0.done.emit(&PhoneDone {
            phase: next,
            dialog_open,
        });
        if next == PhonePhase::Completed {
            self.0.mobile.refresh_later(true);
        }
        if !dialog_open {
            self.dismiss();
        }
    }

    fn reset(&self, change: impl FnOnce(&mut PhoneView)) -> u64 {
        let mut state = self.state();
        state.attempt += 1;
        state.polling += 1;
        state.live = None;
        state.seen.clear();
        change(&mut state.view);
        self.show(&state);
        state.attempt
    }

    pub(super) fn attempt(&self) -> u64 {
        self.state().attempt
    }

    pub(super) fn edit(&self, attempt: u64, change: impl FnOnce(&mut PhoneView)) {
        let mut state = self.state();
        if state.attempt != attempt {
            return;
        }
        change(&mut state.view);
        self.show(&state);
    }

    fn clear_stored(&self) {
        self.0.doc.set(Stored::default());
    }

    pub(super) fn state(&self) -> MutexGuard<'_, State> {
        locked(&self.0.state)
    }

    fn show(&self, state: &State) {
        publish(&self.0.slice, &state.view);
    }
}

pub(super) fn minutes_left(started_at: u64, now: u64) -> u32 {
    let left = (started_at + TTL_MS).saturating_sub(now);
    left.div_ceil(60_000) as u32
}
