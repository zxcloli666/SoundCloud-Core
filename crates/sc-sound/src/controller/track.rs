use crate::speed::Speed;
use crate::track::{Active, TrackSound};

use super::{SoundController, SoundError, SoundOutput};

impl SoundController {
    pub fn set_live_speed(&mut self, speed: Speed) -> SoundOutput {
        self.live_speed = speed.clamped();
        if let Some(active) = &self.state.tracks.active
            && self.current_track.as_ref() == Some(&active.urn)
            && let Some(sound) = self.state.tracks.current_mut()
            && sound.speed != self.live_speed
        {
            sound.speed = self.live_speed;
        }
        self.output(None)
    }

    pub fn set_track(&mut self, urn: Option<String>) -> SoundOutput {
        if self.current_track == urn {
            return self.output(None);
        }
        self.current_track = urn;
        let found = self.current_track.as_ref().and_then(|urn| {
            self.state
                .tracks
                .overrides
                .get(urn)
                .cloned()
                .map(|s| (urn.clone(), s))
        });
        let speed_change = match found {
            Some((urn, sound)) => {
                let baseline = self
                    .state
                    .tracks
                    .active
                    .as_ref()
                    .map_or(self.live_speed, |active| active.baseline);
                let speed = sound.speed;
                self.live_speed = speed;
                self.state.tracks.keep(&urn, sound);
                self.state.tracks.active = Some(Active { urn, baseline });
                Some(speed)
            }
            None => self.state.tracks.active.take().map(|active| {
                self.live_speed = active.baseline;
                active.baseline
            }),
        };
        self.output(speed_change)
    }

    pub fn remember_track(&mut self) -> Result<SoundOutput, SoundError> {
        let Some(urn) = self.current_track.clone() else {
            return Err(SoundError::BadArgs(
                "no track to remember the sound for".to_owned(),
            ));
        };
        let sound = TrackSound {
            speed: self.live_speed,
            eq: self.eq(),
            fx: self.fx(),
            used_at: 0,
        };
        let baseline = self
            .state
            .tracks
            .active
            .as_ref()
            .map_or(self.live_speed, |active| active.baseline);
        self.state.tracks.keep(&urn, sound);
        self.state.tracks.active = Some(Active { urn, baseline });
        Ok(self.output(None))
    }

    pub fn forget_track(&mut self) -> SoundOutput {
        let Some(urn) = self.current_track.clone() else {
            return self.output(None);
        };
        self.state.tracks.overrides.remove(&urn);
        let speed = if self
            .state
            .tracks
            .active
            .as_ref()
            .is_some_and(|active| active.urn == urn)
        {
            self.state.tracks.active.take().map(|active| {
                self.live_speed = active.baseline;
                active.baseline
            })
        } else {
            None
        };
        self.output(speed)
    }
}
