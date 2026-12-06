use std::sync::{Arc, PoisonError, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::played::{Playback, PlayedTrack};
use crate::scrobbler::{Inner, Scrobbler};
use crate::tracker::{Action, Tracker};

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

impl Scrobbler {
    pub fn track_started(&self, track: PlayedTrack, playback: Playback) {
        self.drive(|tracker| tracker.started(track, playback, now_ms()));
    }

    pub fn playback(&self, playback: Playback) {
        self.drive(|tracker| tracker.advance(playback, now_ms()));
    }

    pub fn track_ended(&self) {
        self.drive(|tracker| {
            tracker.ended();
            Vec::new()
        });
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.drive(|tracker| {
            tracker.set_enabled(enabled);
            Vec::new()
        });
    }

    pub fn set_now_playing(&self, now_playing: bool) {
        self.drive(|tracker| {
            tracker.set_now_playing(now_playing);
            Vec::new()
        });
    }

    pub(crate) fn sync_live(&self, tracker: &Tracker) {
        if !*self.0.drawing.borrow() {
            return;
        }
        self.0.live.set_if_changed(tracker.live().clone());
    }

    pub(crate) fn start_drawing_loop(&self) {
        let weak = Arc::downgrade(&self.0);
        let mut drawing = self.0.drawing.clone();
        let handle = self
            .0
            .runtime
            .spawn(async move {
                let mut was = *drawing.borrow_and_update();
                loop {
                    if drawing.changed().await.is_err() {
                        return;
                    }
                    let shown = *drawing.borrow_and_update();
                    if shown && !was {
                        let Some(inner) = weak.upgrade() else {
                            return;
                        };
                        let scrobbler = Scrobbler(inner);
                        let tracker = scrobbler
                            .0
                            .tracker
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner);
                        scrobbler.sync_live(&tracker);
                    }
                    was = shown;
                }
            })
            .abort_handle();
        self.0
            .tasks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(handle);
    }

    fn drive(&self, work: impl FnOnce(&mut Tracker) -> Vec<Action>) {
        let actions = {
            let mut tracker = self
                .0
                .tracker
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let actions = work(&mut tracker);
            self.sync_live(&tracker);
            actions
        };
        for action in actions {
            let weak: Weak<Inner> = Arc::downgrade(&self.0);
            self.0.runtime.spawn(async move {
                match action {
                    Action::NowPlaying(track) => Scrobbler::now_playing_weak(weak, track).await,
                    Action::Submit(track) => Scrobbler::enqueue_weak(weak, track).await,
                }
            });
        }
    }
}
