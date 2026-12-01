use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::time::{Instant, sleep};

use crate::api::TimedView;
use crate::clock::position_at;
use crate::host::{HostState, lock_host};
use crate::rules::{online_guests, strip_track};
use crate::state::Rooms;
use crate::types::{RoomPlaybackStatus, RoomRole, RoomSyncStatus};
use crate::wire::WirePlaybackUpdate;

const MAX_START_LEAD_MS: u64 = 3_000;

impl Rooms {
    pub(crate) fn host_current_update(&self) -> WirePlaybackUpdate {
        let now = self.0.player.now();
        let crossfade_sec = u32::from(self.0.settings.read(|s| s.crossfade_sec));
        let next_track = self.0.player.upcoming().map(|track| strip_track(&track));
        let Some(track) = self.0.player.current() else {
            return WirePlaybackUpdate {
                status: RoomPlaybackStatus::Idle,
                track: None,
                track_urn: None,
                next_track,
                position_ms: 0,
                lead_ms: None,
                rate: now.rate,
                crossfade_sec,
            };
        };
        let loaded = self.is_track_loaded();
        let status = if !now.playing {
            RoomPlaybackStatus::Paused
        } else if loaded {
            RoomPlaybackStatus::Playing
        } else {
            RoomPlaybackStatus::Loading
        };
        let lag = if status == RoomPlaybackStatus::Playing {
            self.one_way_ms()
        } else {
            0.0
        };
        WirePlaybackUpdate {
            status,
            track: Some(strip_track(&track)),
            track_urn: Some(track.urn.clone()),
            next_track,
            position_ms: (self.0.player.position() * 1000.0 + lag).round().max(0.0) as i64,
            lead_ms: None,
            rate: now.rate,
            crossfade_sec,
        }
    }

    pub(crate) async fn host_send(
        &self,
        turn: u64,
        update: WirePlaybackUpdate,
    ) -> Option<TimedView> {
        let _guard = self.0.publish_lock.lock().await;
        self.host_send_locked(turn, update).await
    }

    pub(crate) async fn host_send_locked(
        &self,
        turn: u64,
        update: WirePlaybackUpdate,
    ) -> Option<TimedView> {
        let code = {
            let data = self.data();
            if data.generation != turn || data.role != Some(RoomRole::Host) {
                return None;
            }
            data.room.as_ref().map(|room| room.code.clone())?
        };
        match self.0.api.playback(&code, &update).await {
            Ok(timed) => {
                self.accept_timed(turn, timed.clone(), true, false);
                Some(timed)
            }
            Err(error) => {
                tracing::debug!(%error, "[Rooms] host playback update failed");
                None
            }
        }
    }

    pub(crate) async fn host_gate(&self, turn: u64, host: &Arc<Mutex<HostState>>, urn: String) {
        if !self.is_active_host(turn) {
            return;
        }
        let now = self.0.player.now();
        if let Some(track) = self.0.player.current()
            && track.urn == urn
        {
            self.host_on_track(turn, host, now.play_seq, &track);
        }
        let (matching, wake) = {
            let h = lock_host(host);
            (
                h.pending
                    .as_ref()
                    .is_some_and(|(_, pending_urn)| pending_urn == &urn),
                h.wake.clone(),
            )
        };
        if !matching {
            self.host_schedule_publish(turn, host);
            return;
        }

        let guest_count = self.host_online_guest_count();
        if guest_count > 0 && self.0.player.now().playing {
            let unready = self.host_unready_count(&urn);
            {
                let mut data = self.data();
                if data.generation != turn || data.role != Some(RoomRole::Host) {
                    return;
                }
                data.waiting_for = unready;
                data.sync_status = RoomSyncStatus::Waiting;
            }
            self.publish_sync_only();

            let deadline = Instant::now() + self.0.timing.barrier_timeout;
            let mut rx = self.0.view_tx.subscribe();
            loop {
                if !self.is_active_host(turn) || !self.0.player.now().playing {
                    break;
                }
                if !is_pending(host, &urn) {
                    break;
                }
                let count = self.host_unready_count(&urn);
                {
                    let mut data = self.data();
                    if data.generation == turn
                        && data.role == Some(RoomRole::Host)
                        && data.waiting_for != count
                    {
                        data.waiting_for = count;
                        drop(data);
                        self.publish_sync_only();
                    }
                }
                if count == 0 || Instant::now() >= deadline {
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
            if self.is_active_host(turn) && is_pending(host, &urn) {
                {
                    let mut data = self.data();
                    data.waiting_for = 0;
                    data.sync_status = RoomSyncStatus::Synced;
                }
                self.publish_sync_only();
            }
        }

        if !self.is_active_host(turn) {
            return;
        }
        {
            let mut h = lock_host(host);
            let same = h
                .pending
                .as_ref()
                .is_some_and(|(_, pending_urn)| pending_urn == &urn);
            if !same {
                return;
            }
            h.pending = None;
        }

        let now = self.0.player.now();
        let current = self.0.player.current();
        if current.is_none() || !now.playing || guest_count == 0 {
            self.host_schedule_publish(turn, host);
            return;
        }
        let track = current.unwrap();
        let crossfade_sec = u32::from(self.0.settings.read(|s| s.crossfade_sec));
        let next_track = self.0.player.upcoming().map(|t| strip_track(&t));
        let update = WirePlaybackUpdate {
            status: RoomPlaybackStatus::Playing,
            track: Some(strip_track(&track)),
            track_urn: Some(urn),
            next_track,
            position_ms: 0,
            lead_ms: Some(self.0.timing.start_lead_ms),
            rate: now.rate,
            crossfade_sec,
        };
        let sent = tokio::select! {
            res = self.host_send(turn, update) => res,
            () = wake.notified() => None,
        };
        if let Some(timed) = sent
            && self.is_active_host(turn)
        {
            let wait_ms = (timed.view.playback.at as f64 - self.server_time_ms())
                .ceil()
                .max(0.0) as u64;
            let capped = wait_ms.min(MAX_START_LEAD_MS);
            if capped > 0 {
                tokio::select! {
                    () = sleep(Duration::from_millis(capped)) => {}
                    () = wake.notified() => {}
                }
            }
        }
    }

    fn host_online_guest_count(&self) -> usize {
        self.data()
            .room
            .as_ref()
            .map_or(0, |room| online_guests(room).len())
    }

    fn host_unready_count(&self, urn: &str) -> usize {
        self.data().room.as_ref().map_or(0, |room| {
            online_guests(room)
                .into_iter()
                .filter(|member| member.ready_urn.as_deref() != Some(urn))
                .count()
        })
    }

    pub(crate) fn host_heartbeat(&self, turn: u64, host: &Arc<Mutex<HostState>>) {
        if lock_host(host).pending.is_some() || !self.is_track_loaded() {
            return;
        }
        let playback = match self.data().room.as_ref() {
            Some(room) => room.playback.clone(),
            None => return,
        };
        let expected = self.host_current_update();
        let current_urn = self.0.player.current().map(|t| t.urn.clone());
        if playback.status != expected.status || playback.track_urn != current_urn {
            self.host_schedule_publish(turn, host);
            return;
        }
        if !self.0.player.now().playing {
            return;
        }
        let drift = (position_at(&playback, self.server_time_ms())
            - self.0.player.position() * 1000.0)
            .abs();
        if drift > self.0.timing.host_drift_ms {
            self.host_schedule_publish(turn, host);
        }
    }
}

fn is_pending(host: &Arc<Mutex<HostState>>, urn: &str) -> bool {
    lock_host(host)
        .pending
        .as_ref()
        .is_some_and(|(_, pending_urn)| pending_urn == urn)
}
