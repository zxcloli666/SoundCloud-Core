use crate::played::{Playback, PlayedTrack};
use crate::rules::{NOW_PLAYING_RESEND_MS, is_long_enough, is_restart, played_step, threshold};
use crate::status::{Live, LivePhase};
use crate::stored::Scrobble;

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    NowPlaying(Scrobble),
    Submit(Scrobble),
}

struct Session {
    started_at: i64,
    played: f64,
    last_position: f64,
    done: bool,
    now_playing_at: Option<u64>,
}

pub struct Tracker {
    enabled: bool,
    now_playing: bool,
    has_account: bool,
    playing: bool,
    track: Option<PlayedTrack>,
    session: Option<Session>,
    live: Live,
}

impl Default for Tracker {
    fn default() -> Self {
        Self {
            enabled: true,
            now_playing: true,
            has_account: false,
            playing: false,
            track: None,
            session: None,
            live: Live::default(),
        }
    }
}

impl Tracker {
    pub fn live(&self) -> &Live {
        &self.live
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        if self.enabled != enabled {
            self.enabled = enabled;
            self.drop_session();
        }
    }

    pub fn set_now_playing(&mut self, now_playing: bool) {
        self.now_playing = now_playing;
    }

    pub fn set_account(&mut self, has_account: bool) {
        if self.has_account != has_account {
            self.has_account = has_account;
            self.drop_session();
        }
    }

    pub fn started(&mut self, track: PlayedTrack, playback: Playback, at_ms: u64) -> Vec<Action> {
        self.track = Some(track);
        self.session = None;
        self.playing = false;
        self.advance(playback, at_ms)
    }

    pub fn ended(&mut self) {
        self.track = None;
        self.drop_session();
    }

    pub fn advance(&mut self, playback: Playback, at_ms: u64) -> Vec<Action> {
        let resumed = playback.playing && !self.playing;
        self.playing = playback.playing;
        let Some(track) = self.track.clone() else {
            return Vec::new();
        };
        if !self.enabled || !self.has_account {
            self.drop_session();
            return Vec::new();
        }
        let duration = match track.duration_secs {
            known if known > 0.0 => known,
            _ => playback.duration.max(0.0),
        };
        let eligible = is_long_enough(duration);
        let mut actions = Vec::new();

        if resumed && eligible && self.resend_due(at_ms) {
            actions.extend(self.now_playing_action(&track, duration, at_ms));
        }

        let restarted = self
            .session
            .as_ref()
            .is_some_and(|s| s.done && is_restart(s.last_position, playback.position));
        if self.session.is_none() || restarted {
            self.session = Some(Session {
                started_at: (at_ms / 1000) as i64,
                played: 0.0,
                last_position: playback.position,
                done: false,
                now_playing_at: None,
            });
        }
        let session = self.session.as_mut().expect("session was just set");
        if playback.playing {
            session.played += played_step(session.last_position, playback.position);
        }
        session.last_position = playback.position;

        if playback.playing && eligible && session.now_playing_at.is_none() {
            actions.extend(self.now_playing_action(&track, duration, at_ms));
        }
        let session = self.session.as_mut().expect("session was just set");
        if eligible && !session.done && session.played >= threshold(duration) {
            session.done = true;
            self.live.sent += 1;
            actions.push(Action::Submit(payload(
                &track,
                duration,
                session.started_at,
            )));
        }
        self.publish(eligible, duration);
        actions
    }

    fn resend_due(&self, at_ms: u64) -> bool {
        self.session.as_ref().is_some_and(|s| {
            !s.done
                && s.now_playing_at
                    .is_some_and(|sent| at_ms.saturating_sub(sent) >= NOW_PLAYING_RESEND_MS)
        })
    }

    fn now_playing_action(
        &mut self,
        track: &PlayedTrack,
        duration: f64,
        at_ms: u64,
    ) -> Option<Action> {
        if !self.now_playing {
            return None;
        }
        self.session.as_mut()?.now_playing_at = Some(at_ms);
        Some(Action::NowPlaying(payload(
            track,
            duration,
            (at_ms / 1000) as i64,
        )))
    }

    fn drop_session(&mut self) {
        self.session = None;
        self.live = Live {
            sent: self.live.sent,
            ..Live::default()
        };
    }

    fn publish(&mut self, eligible: bool, duration: f64) {
        let (Some(track), Some(session)) = (&self.track, &self.session) else {
            return;
        };
        self.live = Live {
            urn: Some(track.urn.clone()),
            phase: match (session.done, eligible) {
                (true, _) => LivePhase::Scrobbled,
                (false, true) => LivePhase::Listening,
                (false, false) => LivePhase::Short,
            },
            played: session.played.floor() as u32,
            threshold: threshold(duration).round() as u32,
            sent: self.live.sent,
        };
    }
}

fn payload(track: &PlayedTrack, duration: f64, timestamp: i64) -> Scrobble {
    let rounded = duration.round();
    Scrobble {
        artist: track.artist.clone(),
        title: track.title.clone(),
        timestamp,
        duration_secs: (rounded > 0.0).then_some(rounded as u32),
        url: track
            .url
            .as_deref()
            .map(|url| url.split('?').next().unwrap_or(url).to_owned()),
    }
}
