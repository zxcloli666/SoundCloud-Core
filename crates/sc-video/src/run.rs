use std::sync::{Arc, Weak};
use std::time::Duration;

use sc_app::{Change, WINDOW_KEY};
use sc_player::{CLOCK_KEY, DECK_KEY, NOW_KEY, PREVIEW_KEY, PlayerEvent, QUEUE_KEY};
use tokio::sync::Notify;
use tokio::sync::broadcast::{Receiver, error::RecvError};
use tokio::time::{Instant, sleep_until};

use crate::state::{AudioClock, read_player_clock};
use crate::sync::{DRIFT_JUMP_SEC, safe_rate};
use crate::video::{Inner, Video};

impl Video {
    pub(crate) fn on_player_clock(&self) {
        let Some(clock) = read_player_clock(&self.0.store) else {
            return;
        };
        let now = Instant::now();
        let mut state = self.state();
        let prev = state.audio.position(now);
        let next_pos = clock.pos.max(0.0);
        if (next_pos - prev).abs() > DRIFT_JUMP_SEC {
            state.audio_jumped = true;
            state.last_jump_pos = Some((next_pos, now));
        } else {
            state.last_jump_pos = None;
        }
        state.audio = AudioClock {
            pos: next_pos,
            rate: safe_rate(clock.rate),
            playing: clock.playing,
            received_at: now,
        };
    }

    pub(crate) fn on_seek(&self, pos: f64) -> bool {
        let now = Instant::now();
        let pos = pos.max(0.0);
        let mut state = self.state();
        if state.last_jump_pos.take().is_some_and(|(prev, at)| {
            (prev - pos).abs() < 1e-3
                && now.saturating_duration_since(at) < Duration::from_millis(200)
        }) {
            return false;
        }
        state.audio.pos = pos;
        state.audio.received_at = now;
        true
    }
}

pub(crate) async fn run(
    weak: Weak<Inner>,
    wake: Arc<Notify>,
    mut events: Receiver<PlayerEvent>,
    mut bus: Receiver<Change>,
) {
    let mut deadline = {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        Video(inner).reconcile(false)
    };
    loop {
        let timer = async {
            match deadline {
                Some(at) => sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        enum Step {
            Clock,
            Reconcile,
            Seek(f64),
            Wake,
        }
        let step = tokio::select! {
            change = bus.recv() => match change {
                Ok(Change::Slice(slice)) => match &*slice.key {
                    CLOCK_KEY => Step::Clock,
                    NOW_KEY | PREVIEW_KEY | QUEUE_KEY | DECK_KEY | sc_settings::SLICE_KEY
                    | WINDOW_KEY => Step::Reconcile,
                    _ => continue,
                },
                Ok(Change::Event(_)) => continue,
                Err(RecvError::Lagged(_)) => Step::Clock,
                Err(RecvError::Closed) => return,
            },
            event = events.recv() => match event {
                Ok(PlayerEvent::Seek(pos)) => Step::Seek(pos),
                Ok(PlayerEvent::Track(_) | PlayerEvent::Playing(_) | PlayerEvent::Speed { .. } | PlayerEvent::Ended(_)) => Step::Clock,
                Ok(_) => continue,
                Err(RecvError::Lagged(_)) => Step::Clock,
                Err(RecvError::Closed) => return,
            },
            () = wake.notified() => Step::Wake,
            () = timer => Step::Wake,
        };
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let video = Video(inner);
        let force_seek = match step {
            Step::Clock => {
                video.on_player_clock();
                false
            }
            Step::Seek(pos) => video.on_seek(pos),
            Step::Reconcile | Step::Wake => false,
        };
        deadline = video.reconcile(force_seek);
    }
}
