use std::sync::Weak;

use sc_api::{ApiError, Call};
use tokio::time::Instant;

use crate::load::segment;
use crate::lyrics::{Demand, Inner, Lyrics, State, is_local};
use crate::view::LyricsNotice;
use crate::wire::{AlignStatus, AlignWire};

impl Lyrics {
    pub fn request_align(&self, urn: &str) {
        if is_local(urn) {
            return;
        }
        let playing = self.0.player.now().track;
        let mut state = self.state();
        state.used += 1;
        let used = state.used;
        let slot = state.slots.entry(urn.to_owned()).or_default();
        slot.used = used;
        let align_status = slot.content.as_ref().and_then(|c| c.align_status);
        if slot.align_requesting
            || matches!(
                align_status,
                Some(AlignStatus::Queued | AlignStatus::Synced)
            )
        {
            return;
        }
        if let Some(task) = slot.align_task.take() {
            task.abort();
        }
        slot.align_requesting = true;
        let round = slot.round;
        let weak = self.weak();
        let urn_owned = urn.to_owned();
        let handle = self
            .0
            .runtime
            .spawn(async move { run_align(weak, urn_owned, round).await });
        slot.align_task = Some(handle.abort_handle());
        self.publish(&mut state, urn);
        self.trim(&mut state, playing.as_deref());
    }

    pub(crate) fn maybe_poll_align(&self, state: &mut State, urn: &str, playing: Option<&str>) {
        if self.demand(state, urn, playing) != Demand::Full {
            return;
        }
        let Some(slot) = state.slots.get_mut(urn) else {
            return;
        };
        if slot.align_requesting || slot.align_task.is_some() {
            return;
        }
        let queued = slot.content.as_ref().is_some_and(|c| {
            c.lines.is_empty() && c.has_plain() && c.align_status == Some(AlignStatus::Queued)
        });
        if !queued {
            return;
        }
        let round = slot.round;
        let weak = self.weak();
        let urn_owned = urn.to_owned();
        let handle = self
            .0
            .runtime
            .spawn(async move { run_align_poll(weak, urn_owned, round).await });
        slot.align_task = Some(handle.abort_handle());
    }

    fn land_align(&self, urn: &str, round: u64, result: Result<AlignWire, ApiError>) {
        let playing = self.0.player.now().track;
        let mut notice = None;
        let mut state = self.state();
        let Some(slot) = state.slots.get_mut(urn) else {
            return;
        };
        if slot.round != round {
            return;
        }
        slot.align_requesting = false;
        slot.align_task = None;
        match result {
            Ok(AlignWire { status }) => {
                if let Some(content) = &mut slot.content {
                    content.align_status = Some(status);
                }
                match status {
                    AlignStatus::Queued => {
                        self.publish(&mut state, urn);
                        self.maybe_poll_align(&mut state, urn, playing.as_deref());
                    }
                    AlignStatus::Synced => {
                        slot.started = Some(Instant::now());
                        self.spawn_load(slot, urn);
                        self.publish(&mut state, urn);
                    }
                    AlignStatus::Unavailable | AlignStatus::Available => {
                        self.publish(&mut state, urn);
                    }
                }
            }
            Err(error) => {
                self.publish(&mut state, urn);
                notice = Some(align_notice(urn, &error));
            }
        }
        drop(state);
        if let Some(notice) = notice {
            self.0.notice.emit(&notice);
        }
        self.wake();
    }
}

fn align_notice(urn: &str, error: &ApiError) -> LyricsNotice {
    match error.status() {
        Some(403) => LyricsNotice::AlignStarRequired {
            urn: urn.to_owned(),
        },
        Some(429) => LyricsNotice::AlignRateLimited {
            urn: urn.to_owned(),
            retry_after: error.retry_after().and_then(|s| u32::try_from(s).ok()),
        },
        _ => LyricsNotice::AlignFailed {
            urn: urn.to_owned(),
        },
    }
}

async fn run_align(weak: Weak<Inner>, urn: String, round: u64) {
    let api = {
        let Some(lyrics) = weak.upgrade().map(Lyrics) else {
            return;
        };
        lyrics.0.api.clone()
    };
    let call = Call::post(format!("/lyrics/{}/align", segment(&urn))).silent(&[403, 429]);
    let result = api.call::<AlignWire>(call).await;
    let Some(lyrics) = weak.upgrade().map(Lyrics) else {
        return;
    };
    lyrics.land_align(&urn, round, result);
}

async fn run_align_poll(weak: Weak<Inner>, urn: String, round: u64) {
    let (wait, limit, api) = {
        let Some(lyrics) = weak.upgrade().map(Lyrics) else {
            return;
        };
        (
            lyrics.0.timing.align_poll,
            lyrics.0.timing.align_poll_limit,
            lyrics.0.api.clone(),
        )
    };
    for _ in 0..limit {
        tokio::time::sleep(wait).await;
        let should_poll = {
            let Some(lyrics) = weak.upgrade().map(Lyrics) else {
                return;
            };
            let playing = lyrics.0.player.now().track;
            let mut state = lyrics.state();
            let full = lyrics.demand(&state, &urn, playing.as_deref()) == Demand::Full;
            let Some(slot) = state.slots.get_mut(&urn) else {
                return;
            };
            let queued = slot.round == round
                && full
                && slot.content.as_ref().is_some_and(|c| {
                    c.lines.is_empty()
                        && c.has_plain()
                        && c.align_status == Some(AlignStatus::Queued)
                });
            if !queued {
                if slot.round == round {
                    slot.align_task = None;
                }
                return;
            }
            true
        };
        if !should_poll {
            return;
        }
        let Ok(content) = Lyrics::once_api(&api, &urn).await else {
            continue;
        };
        let Some(lyrics) = weak.upgrade().map(Lyrics) else {
            return;
        };
        let mut state = lyrics.state();
        let Some(slot) = state.slots.get_mut(&urn) else {
            return;
        };
        if slot.round != round {
            return;
        }
        let done = !content.lines.is_empty() || content.align_status != Some(AlignStatus::Queued);
        slot.failed = false;
        slot.content = Some(content);
        slot.drop_display();
        if done {
            slot.align_task = None;
        }
        lyrics.publish(&mut state, &urn);
        drop(state);
        lyrics.wake();
        if done {
            return;
        }
    }
    if let Some(lyrics) = weak.upgrade().map(Lyrics) {
        let mut state = lyrics.state();
        if let Some(slot) = state.slots.get_mut(&urn)
            && slot.round == round
        {
            slot.align_task = None;
        }
    }
}
