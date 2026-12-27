use std::time::Duration;

use sc_model::Track;
use tokio::time::Instant;

use super::Deck;
use super::notice::NoticeKind;
use super::race::Stage;
use super::run::Msg;
use crate::types::Action;

const MAX_SKIP_STREAK: u32 = 3;

#[derive(Default)]
pub(crate) struct Watchdog {
    pub deadline: Option<Instant>,
    after: Option<Duration>,
    streak: u32,
}

impl Watchdog {
    pub fn arm(&mut self, after: Option<Duration>) {
        self.after = after;
        self.bump();
    }

    pub fn bump(&mut self) {
        self.deadline = self.after.map(|after| Instant::now() + after);
    }

    pub fn disarm(&mut self) {
        self.after = None;
        self.deadline = None;
    }

    pub fn take_attempt(&mut self) -> bool {
        if self.streak >= MAX_SKIP_STREAK {
            self.streak = 0;
            return false;
        }
        self.streak += 1;
        true
    }

    pub fn reset_streak(&mut self) {
        self.streak = 0;
    }
}

impl Deck {
    pub(crate) fn stuck_after(&self) -> Option<Duration> {
        let secs = self.settings.skip_stuck_after_sec.as_u16();
        (secs > 0).then(|| {
            self.pace
                .stuck
                .unwrap_or(Duration::from_secs(u64::from(secs)))
        })
    }

    pub(crate) fn on_stuck(&mut self) {
        let Some(loading) = &mut self.loading else {
            if let Some(current) = self.current.clone()
                && !current.ended
                && self.kit.engine.is_buffering()
            {
                self.watchdog.disarm();
                self.skip_unloadable(&current.track, true);
            }
            return;
        };
        let track = loading.plan.track.clone();
        let original = loading.file.urn == track.urn;
        let racing = match &loading.stage {
            Stage::Searching | Stage::Copy(_) => true,
            Stage::Lost => false,
            Stage::Idle => match &loading.race {
                Some(race) if original && race.may_start(&self.kit.copies, &track) => {
                    race.now.notify_one();
                    loading.stage = Stage::Searching;
                    true
                }
                _ => false,
            },
        };
        if racing {
            tracing::info!(urn = %track.urn, "[Deck] load is slow, racing a copy");
            self.watchdog.bump();
            return;
        }
        self.watchdog.disarm();
        if !original {
            self.kit.copies.drop_copy(&track.urn);
        }
        self.skip_unloadable(&track, true);
    }

    pub(crate) fn skip_unloadable(&mut self, track: &Track, stuck: bool) -> bool {
        let player = self.kit.player.clone();
        let (playing, same) = player.read(|state| {
            (
                state.playing,
                state.current_urn() == Some(track.urn.as_str()),
            )
        });
        if !playing || !same || self.stuck_after().is_none() || !player.allowed(Action::Skip) {
            return false;
        }
        if !self.watchdog.take_attempt() {
            self.notice(NoticeKind::SkipHalted, track, None);
            player.pause();
            self.check_servers(track);
            return true;
        }
        if stuck {
            tracing::warn!(urn = %track.urn, "[Deck] load stalled, skipping");
            self.notice(NoticeKind::SkippedStuck, track, None);
        }
        player.next();
        player.read(|state| state.current_urn() != Some(track.urn.as_str()))
    }

    fn check_servers(&self, track: &Track) {
        let api = self.kit.player.0.api.clone();
        let tx = self.kit.tx.clone();
        let urn = track.urn.clone();
        tokio::spawn(async move {
            if api.playback_down().await {
                let _ = tx.send(Msg::ServersDown { urn });
            }
        });
    }

    pub(crate) fn on_servers_down(&self, urn: &str) {
        let (playing, track) = self
            .kit
            .player
            .read(|state| (state.playing, state.current.clone()));
        if let Some(track) = track.filter(|track| !playing && track.urn == urn) {
            self.notice(NoticeKind::ServersDown, &track, None);
        }
    }
}
