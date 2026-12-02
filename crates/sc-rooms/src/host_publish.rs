use std::sync::{Arc, Mutex};

use crate::host::{HostState, lock_host};
use crate::rules::strip_track;
use crate::state::Rooms;
use crate::types::RoomPlaybackStatus;
use crate::wire::WirePlaybackUpdate;

impl Rooms {
    pub(crate) fn host_on_track(
        &self,
        turn: u64,
        host: &Arc<Mutex<HostState>>,
        play_seq: u64,
        track: &sc_model::Track,
    ) {
        if !self.is_active_host(turn) {
            return;
        }
        let first = {
            let mut h = lock_host(host);
            if h.seen_seq == play_seq {
                false
            } else {
                h.seen_seq = play_seq;
                h.pending = Some((play_seq, track.urn.clone()));
                h.wake.notify_waiters();
                true
            }
        };
        if !first {
            return;
        }
        let now = self.0.player.now();
        let crossfade_sec = u32::from(self.0.settings.read(|s| s.crossfade_sec));
        let next_track = self.0.player.upcoming().map(|t| strip_track(&t));
        let update = WirePlaybackUpdate {
            status: RoomPlaybackStatus::Loading,
            track: Some(strip_track(track)),
            track_urn: Some(track.urn.clone()),
            next_track,
            position_ms: 0,
            lead_ms: None,
            rate: now.rate,
            crossfade_sec,
        };
        let weak = self.downgrade();
        let lock = Arc::clone(&self.0.publish_lock);
        self.0.runtime.spawn(async move {
            let _guard = lock.lock().await;
            let Some((api, code)) = weak.upgrade().and_then(|r| r.host_send_target(turn)) else {
                return;
            };
            if let Ok(timed) = api.playback(&code, &update).await
                && let Some(rooms) = weak.upgrade()
            {
                rooms.accept_timed(turn, timed, true, false);
            }
        });
    }

    pub(crate) fn host_schedule_publish(&self, turn: u64, host: &Arc<Mutex<HostState>>) {
        if !self.is_active_host(turn) {
            return;
        }
        {
            let mut h = lock_host(host);
            if h.pending.is_some() || h.publish_queued {
                return;
            }
            h.publish_queued = true;
        }
        let weak = self.downgrade();
        let lock = Arc::clone(&self.0.publish_lock);
        let host = host.clone();
        self.0.runtime.spawn(async move {
            let _guard = lock.lock().await;
            let Some((api, code, update)) = weak.upgrade().and_then(|rooms| {
                let mut h = lock_host(&host);
                h.publish_queued = false;
                if h.pending.is_some() {
                    return None;
                }
                drop(h);
                let (api, code) = rooms.host_send_target(turn)?;
                Some((api, code, rooms.host_current_update()))
            }) else {
                return;
            };
            if let Ok(timed) = api.playback(&code, &update).await
                && let Some(rooms) = weak.upgrade()
            {
                rooms.accept_timed(turn, timed, true, false);
            }
        });
    }
}
