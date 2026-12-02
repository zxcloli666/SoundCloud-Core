use std::time::Duration;

use tokio::time::sleep;

use crate::clock::now_ms;
use crate::player::{Player, PlayerWeak};
use crate::state::State;
use crate::types::SleepKind;
use crate::view::PlayerSleep;

pub const SLEEP_MOST: u32 = 600;

const FADE_MS: f64 = 15_000.0;
const FADE_STEP: Duration = Duration::from_millis(100);
const IDLE_STEP: Duration = Duration::from_secs(1);
const TRACK_STEP: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sleep {
    pub id: u64,
    pub kind: SleepKind,
    pub ends_at: u64,
}

pub(crate) fn fade_gain(left_ms: f64) -> f64 {
    if left_ms >= FADE_MS {
        1.0
    } else {
        (left_ms.max(0.0) / FADE_MS).powi(2)
    }
}

impl Player {
    pub fn sleep(&self) -> PlayerSleep {
        self.0.sleep.get()
    }

    pub fn sleep_start(&self, minutes: u32) {
        let minutes = u64::from(minutes.clamp(1, SLEEP_MOST));
        self.sleep_for(Duration::from_secs(minutes * 60));
    }

    pub fn sleep_for(&self, left: Duration) {
        self.begin_sleep(SleepKind::Time, now_ms() + left.as_millis() as u64);
    }

    pub fn sleep_at_track_end(&self) {
        self.begin_sleep(SleepKind::Track, 0);
    }

    pub fn sleep_cancel(&self) {
        self.change(|state| {
            state.sleep = None;
            state.fade = 1.0;
            self.0.sleep.set(PlayerSleep::default());
        });
    }

    pub(crate) fn sleep_holds_track_end(&self) -> bool {
        self.read(|state| {
            state
                .sleep
                .is_some_and(|sleep| sleep.kind == SleepKind::Track)
        })
    }

    pub(crate) fn sleep_track_ended(&self) -> bool {
        self.change(|state| {
            let holds = state
                .sleep
                .is_some_and(|sleep| sleep.kind == SleepKind::Track);
            if holds {
                self.finish_sleep(state);
            }
            holds
        })
    }

    pub(crate) fn set_duration(&self, seq: u64, duration: f64) {
        let mut state = self.state();
        if state.play_seq == seq {
            state.duration = Some(duration);
        }
    }

    fn begin_sleep(&self, kind: SleepKind, ends_at: u64) {
        let id = self.change(|state| {
            state.sleep_id += 1;
            let sleep = Sleep {
                id: state.sleep_id,
                kind,
                ends_at,
            };
            state.sleep = Some(sleep);
            state.fade = 1.0;
            self.0.sleep.set(PlayerSleep {
                kind: Some(kind),
                ends_at: (kind == SleepKind::Time).then_some(ends_at),
            });
            sleep.id
        });
        tracing::info!(?kind, "[Player] sleep timer started");
        self.0.runtime.spawn(watch(self.downgrade(), id));
    }

    fn finish_sleep(&self, state: &mut State) {
        state.sleep = None;
        state.fade = 1.0;
        state.playing = false;
        self.0.sleep.set(PlayerSleep::default());
        tracing::info!("[Player] sleep timer paused the music");
    }

    fn sleep_step(&self, id: u64) -> Option<Duration> {
        self.change(|state| {
            let run = state.sleep.filter(|run| run.id == id)?;
            let left = match run.kind {
                SleepKind::Time => run.ends_at.saturating_sub(now_ms()) as f64,
                SleepKind::Track => {
                    let Some(duration) = state.duration else {
                        state.fade = 1.0;
                        return Some(TRACK_STEP);
                    };
                    (duration - state.position()).max(0.0) / state.rate * 1000.0
                }
            };
            if run.kind == SleepKind::Time && left <= 0.0 {
                self.finish_sleep(state);
                return None;
            }
            state.fade = fade_gain(left);
            let step = match run.kind {
                _ if left <= FADE_MS + IDLE_STEP.as_millis() as f64 => FADE_STEP,
                SleepKind::Time => IDLE_STEP,
                SleepKind::Track => TRACK_STEP,
            };
            Some(step)
        })
    }
}

async fn watch(weak: PlayerWeak, id: u64) {
    while let Some(wait) = weak.upgrade().and_then(|player| player.sleep_step(id)) {
        sleep(wait).await;
    }
}
