use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use sc_audio::Crossfade;
use sc_model::Track;
use serde_json::Value;
use tokio::sync::Notify;
use tokio::time::Instant;

use super::Deck;
use super::copy::length;
use super::job::Job;
use super::notice::{NoticeKind, PlayerDeck};
use super::race::{Race, Stage};
use crate::event::TrackStart;

const STORAGE_SOURCE: &str = "storage";

#[derive(Clone)]
pub(crate) struct Plan {
    pub track: Arc<Track>,
    pub file: Option<Arc<Track>>,
    pub start: f64,
    pub seq: u64,
    pub fresh: bool,
}

pub(crate) struct Loading {
    pub epoch: u64,
    pub plan: Plan,
    pub file: Arc<Track>,
    pub race: Option<Race>,
    pub stage: Stage,
    pub downloading: bool,
    pub progress: f64,
    pub received: u64,
    pub slow_at: Option<Instant>,
    pub sought: Option<f64>,
}

#[derive(Clone)]
pub(crate) struct Current {
    pub epoch: u64,
    pub seq: u64,
    pub track: Arc<Track>,
    pub file: Arc<Track>,
    pub duration: f64,
    pub accepted_short: bool,
    pub ended: bool,
    pub received: u64,
    pub pending_seek: Option<f64>,
}

impl Deck {
    pub(crate) fn on_track(&mut self, start: TrackStart) {
        self.account_previous();
        self.ended = None;
        self.flush_seek();
        self.flush_listened();
        if let Some(scrobbler) = &self.scrobbler {
            scrobbler.track_ended();
        }
        let crossfade = self
            .crossfade
            .take()
            .filter(|(seq, _)| *seq == start.play_seq)
            .map(|(_, crossfade)| crossfade)
            .or_else(|| {
                self.kit
                    .player
                    .take_requested_crossfade()
                    .map(|ms| Crossfade {
                        ms,
                        curve: super::crossfade::curve_of(self.settings.crossfade_curve),
                    })
            });
        let mut start_pos = start.start;
        if start_pos <= 0.0 {
            let duration = f64::from(length(&start.track)) / 1000.0;
            start_pos = super::trim::trim_start_for(
                &self.settings,
                self.kit.player.has_start_gate(),
                &start.track.urn,
                duration,
            );
        }
        let plan = Plan {
            track: start.track,
            file: None,
            start: start_pos,
            seq: start.play_seq,
            fresh: start.fresh,
        };
        if plan.fresh {
            self.refresh(&plan.track);
        }
        self.begin_load(plan, crossfade);
    }

    pub(crate) fn on_clear(&mut self) {
        self.account_previous();
        self.ended = None;
        self.flush_seek();
        self.flush_listened();
        if let Some(scrobbler) = &self.scrobbler {
            scrobbler.track_ended();
        }
        self.kit.epoch.fetch_add(1, Ordering::SeqCst);
        self.kit.engine.stop();
        self.loading = None;
        self.current = None;
        self.crossfade = None;
        self.awaiting_engine = false;
        self.watchdog.disarm();
        self.pos = 0.0;
        self.kit.player.0.playing.send_replace(None);
        self.kit.player.set_transport(None, None);
        self.show(PlayerDeck::default());
    }

    pub(crate) fn reload(&mut self, start: f64) {
        let Some(current) = self.current.clone() else {
            return;
        };
        let plan = Plan {
            track: current.track,
            file: Some(current.file),
            start,
            seq: current.seq,
            fresh: false,
        };
        self.begin_load(plan, None);
    }

    pub(crate) fn begin_load(&mut self, plan: Plan, crossfade: Option<Crossfade>) {
        let epoch = self.kit.epoch.fetch_add(1, Ordering::SeqCst) + 1;
        if crossfade.is_none() {
            self.kit.engine.stop();
        }
        self.current = None;
        self.awaiting_engine = true;
        self.watchdog.disarm();
        let gate = self.kit.player.start_gate();
        let has_gate = gate.is_some();
        let file = if has_gate {
            plan.track.clone()
        } else {
            plan.file
                .clone()
                .unwrap_or_else(|| self.file_for(&plan.track))
        };
        let copy = file.urn != plan.track.urn;
        let race = (!copy && !has_gate).then(|| Race {
            after: self.pace.copy_race,
            now: Arc::new(Notify::new()),
            storage: Arc::new(AtomicBool::new(false)),
            allowed: self.settings.play_alt_uploads,
        });
        let player = &self.kit.player;
        player.set_transport(None, None);
        player.set_clock_for(
            plan.start,
            false,
            crate::clock::now_ms(),
            plan.seq,
            self.seek_seq,
        );
        self.pos = plan.start;
        let paused = (plan.start > 0.0 && crossfade.is_none())
            || !player.read(|state| state.playing)
            || has_gate;
        self.show(PlayerDeck {
            file: Some(file.urn.clone()),
            copy,
            loading: true,
            duration: Some(f64::from(length(&file)) / 1000.0),
        });
        tracing::info!(urn = %plan.track.urn, file = %file.urn, start = plan.start, "[Deck] loading");
        let job = Job {
            epoch,
            track: plan.track.clone(),
            file: file.clone(),
            start: plan.start,
            paused,
            crossfade,
            race: race.clone(),
            gate,
        };
        self.loading = Some(Loading {
            epoch,
            plan,
            file,
            race,
            stage: Stage::Idle,
            downloading: false,
            progress: 0.0,
            received: 0,
            slow_at: None,
            sought: None,
        });
        tokio::spawn(self.kit.loader().run(job));
    }

    pub(crate) fn on_downloading(&mut self, epoch: u64) {
        let slow_at = Instant::now() + self.pace.slow_load;
        let stuck_after = self.stuck_after();
        let Some(loading) = self
            .loading
            .as_mut()
            .filter(|loading| loading.epoch == epoch)
        else {
            return;
        };
        loading.downloading = true;
        loading.slow_at = Some(slow_at);
        self.kit.engine.stop();
        self.watchdog.arm(stuck_after);
    }

    pub(crate) fn on_race(&mut self, epoch: u64, stage: Stage) {
        if let Some(loading) = self
            .loading
            .as_mut()
            .filter(|loading| loading.epoch == epoch)
        {
            tracing::info!(urn = %loading.plan.track.urn, ?stage, "[Deck] copy race");
            loading.stage = stage;
        }
    }

    pub(crate) fn on_progress(&mut self, urn: &str, value: &Value) {
        let received = value.get("downloaded").and_then(Value::as_u64).unwrap_or(0);
        let Some(loading) = self.loading.as_mut().filter(|loading| loading.downloading) else {
            if let Some(current) = &mut self.current
                && urn == current.file.urn
                && received > current.received
            {
                current.received = received;
                if self.watchdog.deadline.is_some() {
                    self.watchdog.bump();
                }
            }
            return;
        };
        let racing = matches!(&loading.stage, Stage::Copy(copy) if copy == urn);
        let own = urn == loading.file.urn;
        if !own && !racing {
            return;
        }
        if own
            && value.get("source").and_then(Value::as_str) == Some(STORAGE_SOURCE)
            && let Some(race) = &loading.race
        {
            race.storage.store(true, Ordering::Relaxed);
        }
        let progress = value.get("progress").and_then(Value::as_f64).unwrap_or(0.0);
        let grew = progress > loading.progress || received > loading.received;
        loading.progress = loading.progress.max(progress);
        loading.received = loading.received.max(received);
        if grew || racing {
            self.watchdog.bump();
        }
    }

    pub(crate) fn on_gating(&mut self, epoch: u64) {
        if self
            .loading
            .as_ref()
            .is_some_and(|loading| loading.epoch == epoch)
        {
            self.watchdog.disarm();
        }
    }

    pub(crate) fn on_slow(&mut self) {
        let Some(loading) = &self.loading else {
            return;
        };
        if loading.downloading && loading.progress <= 0.0 && loading.received == 0 {
            self.notice(NoticeKind::SlowLoad, &loading.plan.track, None);
        }
    }
}
