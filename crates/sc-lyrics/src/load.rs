use std::sync::Weak;
use std::time::Duration;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use sc_api::{ApiError, Call};
use tokio::time::Instant;

use crate::content::Content;
use crate::lyrics::{Demand, Inner, Lyrics, Slot, State, is_local};
use crate::timing::Timing;
use crate::wire::Wire;

const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

pub(crate) fn segment(value: &str) -> String {
    utf8_percent_encode(value, COMPONENT).to_string()
}

impl Lyrics {
    pub fn open(&self, urn: &str) {
        *self.state().watch.entry(urn.to_owned()).or_default() += 1;
        self.ensure(urn);
        self.wake();
    }

    pub fn close(&self, urn: &str) {
        let playing = self.0.player.now().track;
        let mut state = self.state();
        if let Some(count) = state.watch.get_mut(urn) {
            *count -= 1;
            if *count == 0 {
                state.watch.remove(urn);
            }
        }
        if self.demand(&state, urn, playing.as_deref()) == Demand::No
            && let Some(slot) = state.slots.get_mut(urn)
            && !slot.align_requesting
            && let Some(task) = slot.align_task.take()
        {
            task.abort();
        }
        drop(state);
        self.wake();
    }

    pub fn follow(&self, on: bool) {
        self.state().follow = on;
        self.ensure_playing(on);
        self.wake();
    }

    pub fn retry(&self, urn: &str) {
        let mut state = self.state();
        let playing = self.0.player.now().track;
        if is_local(urn) {
            return;
        }
        state.used += 1;
        let used = state.used;
        let slot = state.slots.entry(urn.to_owned()).or_default();
        slot.used = used;
        slot.started = Some(Instant::now());
        self.spawn_load(slot, urn);
        self.publish(&mut state, urn);
        self.trim(&mut state, playing.as_deref());
    }

    pub(crate) fn ensure(&self, urn: &str) {
        let playing = self.0.player.now().track;
        let mut state = self.state();
        self.ensure_in(&mut state, urn, playing.as_deref());
    }

    pub(crate) fn ensure_in(&self, state: &mut State, urn: &str, playing: Option<&str>) {
        if is_local(urn) || self.demand(state, urn, playing) == Demand::No {
            return;
        }
        state.used += 1;
        let used = state.used;
        let slot = state.slots.entry(urn.to_owned()).or_default();
        slot.used = used;
        let loaded = slot
            .content
            .as_ref()
            .is_some_and(|content| !content.pending)
            && !slot.failed;
        if !loaded {
            slot.started = Some(Instant::now());
            if slot.task.is_none() {
                self.spawn_load(slot, urn);
            }
        } else {
            self.maybe_poll_align(state, urn, playing);
        }
        self.publish(state, urn);
        self.trim(state, playing);
    }

    pub(crate) fn spawn_load(&self, slot: &mut Slot, urn: &str) {
        if let Some(task) = slot.task.take() {
            task.abort();
        }
        if !slot.align_requesting
            && let Some(task) = slot.align_task.take()
        {
            task.abort();
        }
        slot.round += 1;
        slot.fetching = true;
        let round = slot.round;
        let weak = self.weak();
        let urn = urn.to_owned();
        let handle = self
            .0
            .runtime
            .spawn(async move { run_load(weak, urn, round).await });
        slot.task = Some(handle.abort_handle());
    }

    pub(crate) fn show(&self, urn: &str, content: Content) {
        let playing = self.0.player.now().track;
        let mut state = self.state();
        state.used += 1;
        let used = state.used;
        let slot = state.slots.entry(urn.to_owned()).or_default();
        if let Some(task) = slot.task.take() {
            task.abort();
        }
        if let Some(task) = slot.align_task.take() {
            task.abort();
        }
        slot.align_requesting = false;
        slot.round += 1;
        slot.used = used;
        slot.content = Some(content);
        slot.drop_display();
        slot.failed = false;
        slot.fetching = false;
        slot.polling = false;
        self.publish(&mut state, urn);
        self.trim(&mut state, playing.as_deref());
        drop(state);
        self.wake();
    }

    pub(crate) fn invalidate(&self, urn: &str) {
        let mut state = self.state();
        let Some(slot) = state.slots.get_mut(urn) else {
            return;
        };
        slot.started = Some(Instant::now());
        self.spawn_load(slot, urn);
        self.publish(&mut state, urn);
    }

    fn begin(&self, urn: &str, round: u64) -> bool {
        let mut state = self.state();
        let Some(slot) = state.slots.get_mut(urn) else {
            return false;
        };
        if slot.round != round {
            return false;
        }
        slot.fetching = true;
        self.publish(&mut state, urn);
        true
    }

    fn land(&self, urn: &str, round: u64, result: Result<Content, ApiError>) -> Option<Duration> {
        let playing = self.0.player.now().track;
        let mut state = self.state();
        let demand = self.demand(&state, urn, playing.as_deref());
        let timing = &self.0.timing;
        let slot = state.slots.get_mut(urn)?;
        if slot.round != round {
            return None;
        }
        slot.fetching = false;
        let failed_now = result.is_err();
        match result {
            Ok(content) => {
                slot.failed = false;
                slot.content = Some(content);
                slot.drop_display();
            }
            Err(error) => {
                tracing::warn!(%error, "[Lyrics] fetch failed");
                slot.failed = true;
            }
        }
        let pending = slot.content.as_ref().is_some_and(|content| content.pending) && !slot.failed;
        let waited = slot.started.map_or(Duration::ZERO, |at| at.elapsed());
        let delay = pending
            .then(|| poll_delay(timing, waited, demand))
            .flatten();
        slot.polling = delay.is_some();
        if delay.is_none() {
            slot.task = None;
        }
        self.publish(&mut state, urn);
        if !failed_now {
            self.maybe_poll_align(&mut state, urn, playing.as_deref());
        }
        drop(state);
        self.wake();
        delay
    }

    pub(crate) async fn once_api(api: &sc_api::Api, urn: &str) -> Result<Content, ApiError> {
        let call = Call::get(format!("/lyrics/{}", segment(urn))).silent(&[404]);
        match api.call::<Option<Wire>>(call).await {
            Ok(Some(wire)) => Ok(Content::from_wire(wire, false)),
            Ok(None) => Ok(Content::none()),
            Err(error) if error.status() == Some(404) => Ok(Content::none()),
            Err(error) => Err(error),
        }
    }
}

async fn run_load(weak: Weak<Inner>, urn: String, round: u64) {
    loop {
        let (waiting, api, retry) = {
            let Some(lyrics) = weak.upgrade().map(Lyrics) else {
                return;
            };
            if !lyrics.begin(&urn, round) {
                return;
            }
            (
                lyrics.pending_own(&urn),
                lyrics.0.api.clone(),
                lyrics.0.timing.retry,
            )
        };
        let result = match waiting {
            Some(waiting) => Ok(Content::local_own(&waiting.input, true)),
            None => match Lyrics::once_api(&api, &urn).await {
                Ok(content) => Ok(content),
                Err(_) => {
                    tokio::time::sleep(retry).await;
                    if weak.strong_count() == 0 {
                        return;
                    }
                    Lyrics::once_api(&api, &urn).await
                }
            },
        };
        let delay = {
            let Some(lyrics) = weak.upgrade().map(Lyrics) else {
                return;
            };
            lyrics.land(&urn, round, result)
        };
        match delay {
            Some(delay) => tokio::time::sleep(delay).await,
            None => return,
        }
    }
}

fn poll_delay(timing: &Timing, waited: Duration, demand: Demand) -> Option<Duration> {
    match demand {
        Demand::No => None,
        Demand::Quiet => Some(timing.background),
        Demand::Full if waited >= timing.poll_limit => None,
        Demand::Full if waited < timing.poll_fast_window => Some(timing.poll_fast),
        Demand::Full => Some(timing.poll_slow),
    }
}
