use sc_rpc::RpcError;
use sc_sound::{Active, TrackSound};

use crate::sound::{Sound, State, bad};
use crate::speed::{Live, apply_speed, speed_of};

impl Sound {
    pub fn remember(&self) -> Result<(), RpcError> {
        let now = self.0.player.now();
        let Some(urn) = now.track.clone() else {
            return Err(bad("no track to remember the sound for".to_owned()));
        };
        let speed = speed_of(&now);
        self.change(|state| {
            let sound = TrackSound {
                speed,
                eq: state.eq(),
                fx: state.fx(),
                used_at: 0,
            };
            let baseline = state
                .tracks
                .active
                .as_ref()
                .map_or(speed, |active| active.baseline);
            state.tracks.keep(&urn, sound);
            state.tracks.active = Some(Active { urn, baseline });
        });
        Ok(())
    }

    pub fn forget(&self) {
        let Some(urn) = self.0.player.now().track else {
            return;
        };
        self.change(|state| {
            state.tracks.overrides.remove(&urn);
            let was_active = state
                .tracks
                .active
                .as_ref()
                .is_some_and(|active| active.urn == urn);
            if was_active && let Some(active) = state.tracks.active.take() {
                apply_speed(active.baseline, &self.0.player);
            }
        });
    }

    pub(crate) fn on_live(&self, live: Live) {
        self.change(|state| {
            let moved = state.live.track != live.track;
            state.live = live;
            if moved {
                self.sync_track(state);
            } else {
                let actual = speed_of(&self.0.player.now());
                if state.live.speed == actual {
                    capture(state);
                } else {
                    state.live.speed = actual;
                }
            }
        });
    }

    pub(crate) fn sync_track(&self, state: &mut State) {
        let found = state.live.track.as_ref().and_then(|urn| {
            let sound = state.tracks.overrides.get(urn)?;
            Some((urn.clone(), sound.clone()))
        });
        let Some((urn, sound)) = found else {
            if let Some(active) = state.tracks.active.take() {
                apply_speed(active.baseline, &self.0.player);
                state.live.speed = active.baseline;
            }
            return;
        };
        let baseline = state
            .tracks
            .active
            .as_ref()
            .map_or(state.live.speed, |active| active.baseline);
        let speed = sound.speed;
        apply_speed(speed, &self.0.player);
        state.live.speed = speed;
        state.tracks.keep(&urn, sound);
        state.tracks.active = Some(Active { urn, baseline });
    }
}

fn capture(state: &mut State) {
    let speed = state.live.speed;
    let playing = state.live.track.clone();
    let Some(active) = &state.tracks.active else {
        return;
    };
    if playing.as_ref() != Some(&active.urn) {
        return;
    }
    let unchanged = state
        .tracks
        .current()
        .is_none_or(|sound| sound.speed == speed);
    if !unchanged && let Some(sound) = state.tracks.current_mut() {
        sound.speed = speed;
    }
}
