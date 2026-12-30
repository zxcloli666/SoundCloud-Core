use super::Player;
use crate::event::{PlayerEvent, TrackStart};
use crate::state::{Marks, State};

impl Player {
    pub(super) fn announce(&self, state: &mut State, before: &Marks) {
        let restored = std::mem::take(&mut state.restored);
        match &state.current {
            Some(track) if before.play_seq != state.play_seq => {
                self.emit(PlayerEvent::Track(TrackStart {
                    track: track.clone(),
                    play_seq: state.play_seq,
                    start: state.start,
                    playing: state.playing,
                    fresh: !restored,
                }));
            }
            None if before.current.is_some() => {
                self.emit(PlayerEvent::Clear);
            }
            _ if before.playing != state.playing => {
                self.emit(PlayerEvent::Playing(state.playing));
            }
            _ => {}
        }
        if before.volume != state.volume {
            self.emit(PlayerEvent::Volume(state.volume));
        }
        if before.fade != state.fade {
            self.emit(PlayerEvent::Fade(state.fade));
        }
        let pitch = state.pitch_effective();
        if before.rate != state.rate || before.pitch != pitch {
            self.emit(PlayerEvent::Speed {
                rate: state.rate,
                pitch,
            });
        }
        if before.ab_loop != state.ab_loop {
            self.emit(PlayerEvent::AbLoop(state.ab_loop));
        }
    }
}
