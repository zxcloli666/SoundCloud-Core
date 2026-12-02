use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::time::{Instant, sleep};

use crate::clock::position_at;
use crate::drift::{DRIFT_SEEK_SEC, DriftAction, evaluate_drift};
use crate::guest::{GuestState, lock_guest};
use crate::state::Rooms;
use crate::types::{RoomPlaybackStatus, RoomSyncStatus};

const MAX_START_LEAD_MS: u64 = 3_000;
const ZERO_SEEK_EPS_MS: f64 = 10.0;

struct GateGuard(Arc<Mutex<GuestState>>);

impl GateGuard {
    fn enter(guest: &Arc<Mutex<GuestState>>) -> Self {
        lock_guest(guest).gating_count += 1;
        Self(guest.clone())
    }
}

impl Drop for GateGuard {
    fn drop(&mut self) {
        let mut g = lock_guest(&self.0);
        g.gating_count = g.gating_count.saturating_sub(1);
    }
}

impl Rooms {
    pub(crate) fn guest_check_drift(&self, guest: &Arc<Mutex<GuestState>>, force: bool) {
        let (gating, was_nudging, last_align) = {
            let g = lock_guest(guest);
            (g.is_gating(), g.nudging, g.last_align)
        };
        if gating || !self.0.player.now().playing || !self.is_track_loaded() {
            return;
        }
        let pb = match self.data().room.as_ref() {
            Some(room) => room.playback.clone(),
            None => return,
        };
        if pb.status != RoomPlaybackStatus::Playing {
            return;
        }
        let current_urn = self.0.player.current().map(|t| t.urn.clone());
        if current_urn != pb.track_urn {
            return;
        }
        let expected_sec = position_at(&pb, self.server_time_ms()) / 1000.0;
        let actual_sec = self.0.player.position();
        let duration = self.track_duration();
        let cooldown_ready =
            last_align.is_none_or(|at| at.elapsed() >= self.0.timing.align_cooldown);
        let Some(decision) = evaluate_drift(
            expected_sec,
            actual_sec,
            duration,
            was_nudging,
            force,
            cooldown_ready,
        ) else {
            return;
        };

        match decision.action {
            DriftAction::Hold => {
                self.0.player.set_rate_nudge(1.0);
                lock_guest(guest).nudging = false;
            }
            DriftAction::Nudge { factor } => {
                self.0.player.set_rate_nudge(factor);
                lock_guest(guest).nudging = true;
            }
            DriftAction::Seek { target } => {
                self.0.player.set_rate_nudge(1.0);
                {
                    let mut g = lock_guest(guest);
                    g.nudging = false;
                    g.last_align = Some(Instant::now());
                }
                self.0.player.room_align(target);
            }
        }

        let visible_changed = {
            let mut data = self.data();
            let diff = data.sync_status != decision.sync;
            data.sync_status = decision.sync;
            data.nudging = decision.nudging;
            data.drift_ms = decision.drift_ms;
            diff
        };
        if visible_changed {
            self.publish_sync_only();
        }
    }

    pub(crate) async fn guest_gate(
        &self,
        turn: u64,
        guest: &Arc<Mutex<GuestState>>,
        urn: String,
    ) -> Option<f64> {
        let _guard = GateGuard::enter(guest);
        let wake = lock_guest(guest).wake.clone();
        let code = self.data().room.as_ref().map(|room| room.code.clone());
        if let Some(code) = code {
            let weak = self.downgrade();
            let api = self.0.api.clone();
            let urn_ready = urn.clone();
            self.0.runtime.spawn(async move {
                if let Ok(timed) = api.ready(&code, &urn_ready).await
                    && let Some(rooms) = weak.upgrade()
                {
                    rooms.accept_timed(turn, timed, true, false);
                }
            });
        }

        let deadline = Instant::now() + self.0.timing.gate_timeout;
        let mut rx = self.0.view_tx.subscribe();
        loop {
            if !self.is_active_guest(turn) {
                return None;
            }
            let ready = match self.data().room.as_ref() {
                None => true,
                Some(room) => {
                    room.playback.track_urn.as_deref() != Some(urn.as_str())
                        || room.playback.status != RoomPlaybackStatus::Loading
                }
            };
            if ready || Instant::now() >= deadline {
                break;
            }
            tokio::select! {
                changed = rx.changed() => {
                    if changed.is_err() {
                        break;
                    }
                }
                () = wake.notified() => {}
                () = tokio::time::sleep_until(deadline) => break,
            }
        }

        if !self.is_active_guest(turn) {
            return None;
        }
        let pb = self.data().room.as_ref()?.playback.clone();
        if pb.track_urn.as_deref() != Some(urn.as_str()) {
            return None;
        }
        if pb.status != RoomPlaybackStatus::Playing {
            {
                let mut data = self.data();
                if data.generation == turn {
                    data.sync_status = RoomSyncStatus::Synced;
                    data.drift_ms = 0;
                    data.nudging = false;
                }
            }
            self.publish_sync_only();
            return (pb.position_ms as f64 >= ZERO_SEEK_EPS_MS)
                .then_some(pb.position_ms as f64 / 1000.0);
        }
        let pos_ms = position_at(&pb, self.server_time_ms());
        if pos_ms < 0.0 {
            let wait_ms = ((-pos_ms / pb.rate.max(0.5)).ceil() as u64).min(MAX_START_LEAD_MS);
            if wait_ms > 0 {
                let until = Instant::now() + Duration::from_millis(wait_ms);
                loop {
                    tokio::select! {
                        () = sleep(until.saturating_duration_since(Instant::now())) => break,
                        () = wake.notified() => {
                            if !self.is_active_guest(turn) {
                                return None;
                            }
                            let still_same = self.data().room.as_ref().is_some_and(|room| {
                                room.playback.track_urn.as_deref() == Some(urn.as_str())
                                    && room.playback.status == RoomPlaybackStatus::Playing
                            });
                            if !still_same {
                                break;
                            }
                        }
                        changed = rx.changed() => {
                            if changed.is_err() || !self.is_active_guest(turn) {
                                return None;
                            }
                            let still_same = self.data().room.as_ref().is_some_and(|room| {
                                room.playback.track_urn.as_deref() == Some(urn.as_str())
                                    && room.playback.status == RoomPlaybackStatus::Playing
                            });
                            if !still_same {
                                break;
                            }
                        }
                    }
                }
            }
            if !self.is_active_guest(turn) {
                return None;
            }
            {
                let mut data = self.data();
                if data.generation == turn {
                    data.sync_status = RoomSyncStatus::Synced;
                    data.drift_ms = 0;
                    data.nudging = false;
                }
            }
            self.publish_sync_only();
            return None;
        }
        {
            let mut data = self.data();
            if data.generation == turn {
                data.sync_status = RoomSyncStatus::Synced;
                data.drift_ms = 0;
                data.nudging = false;
            }
        }
        self.publish_sync_only();
        let start_seek = pb.position_ms > 0 || pos_ms >= DRIFT_SEEK_SEC * 1000.0;
        (start_seek && pos_ms >= ZERO_SEEK_EPS_MS).then_some(pos_ms / 1000.0)
    }
}
