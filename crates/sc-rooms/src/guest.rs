use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sc_player::Action;
use sc_settings::RoomCrossfade;
use tokio::sync::Notify;
use tokio::time::{Instant, MissedTickBehavior, interval};

use crate::rules::member_name;
use crate::state::Rooms;
use crate::types::{RoomNoticeKind, RoomPlaybackStatus, RoomRole, RoomSyncStatus};
use crate::wire::{WirePlayback, WireRoomView};

pub(crate) struct GuestState {
    pub gating_count: usize,
    pub last_signature: String,
    pub last_align: Option<Instant>,
    pub last_notice: Option<Instant>,
    pub nudging: bool,
    pub wake: Arc<Notify>,
}

impl GuestState {
    pub(crate) fn is_gating(&self) -> bool {
        self.gating_count > 0
    }
}

impl Rooms {
    pub(crate) fn attach_guest(&self, turn: u64) {
        if !self.is_active_guest(turn) {
            return;
        }
        let wake = Arc::new(Notify::new());
        let guest = Arc::new(Mutex::new(GuestState {
            gating_count: 0,
            last_signature: String::new(),
            last_align: None,
            last_notice: None,
            nudging: false,
            wake: wake.clone(),
        }));
        {
            let data = self.data();
            if data.saved_queue.is_none() {
                drop(data);
                let saved = self.0.player.take_saved_queue();
                let mut data = self.data();
                if data.generation == turn && data.role == Some(RoomRole::Guest) {
                    data.saved_queue = Some(saved);
                } else {
                    drop(data);
                    self.0.player.restore_saved_queue(saved);
                    return;
                }
            }
        }
        self.0.player.set_room_crossfade(false);
        self.0.player.set_rate_nudge(1.0);

        let weak_dir = self.downgrade();
        let guest_dir = guest.clone();
        self.0.player.set_director(Some(Arc::new(move |action| {
            if action != Action::Advance
                && let Some(rooms) = weak_dir.upgrade()
            {
                rooms.guest_notice_host_leads(&guest_dir);
            }
            false
        })));

        let weak_gate = self.downgrade();
        let guest_gate = guest.clone();
        self.0.player.set_start_gate(Some(Arc::new(move |urn| {
            let weak = weak_gate.clone();
            let guest = guest_gate.clone();
            Box::pin(async move {
                match weak.upgrade() {
                    Some(rooms) => rooms.guest_gate(turn, &guest, urn).await,
                    None => None,
                }
            })
        })));

        let view_task = {
            let weak = self.downgrade();
            let guest = guest.clone();
            let mut rx = self.0.view_tx.subscribe();
            self.0.runtime.spawn(async move {
                if let Some(view) = rx.borrow().clone() {
                    let Some(rooms) = weak.upgrade() else {
                        return;
                    };
                    rooms.guest_follow(turn, &guest, &view);
                }
                while rx.changed().await.is_ok() {
                    let Some(rooms) = weak.upgrade() else {
                        return;
                    };
                    if !rooms.is_active_guest(turn) {
                        return;
                    }
                    if let Some(view) = rx.borrow().clone() {
                        rooms.guest_follow(turn, &guest, &view);
                    }
                }
            })
        };

        let drift_task = {
            let weak = self.downgrade();
            let guest = guest.clone();
            let delay = self.0.timing.drift_check;
            self.0.runtime.spawn(async move {
                let mut tick = interval(delay);
                tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
                tick.tick().await;
                loop {
                    tick.tick().await;
                    let Some(rooms) = weak.upgrade() else {
                        return;
                    };
                    if !rooms.is_active_guest(turn) {
                        return;
                    }
                    rooms.guest_check_drift(&guest, false);
                }
            })
        };

        let installed = {
            let mut data = self.data();
            if data.generation == turn && data.role == Some(RoomRole::Guest) {
                data.guest_wake = Some(wake);
                data.role_tasks.push(view_task.abort_handle());
                data.role_tasks.push(drift_task.abort_handle());
                true
            } else {
                false
            }
        };
        if !installed {
            view_task.abort();
            drift_task.abort();
            self.0.player.set_director(None);
            self.0.player.set_start_gate(None);
            self.0.player.set_rate_nudge(1.0);
        }
    }

    pub(crate) fn detach_guest(&self, restore_queue: bool) {
        self.0.player.set_start_gate(None);
        self.0.player.set_rate_nudge(1.0);
        let (saved, wake) = {
            let mut data = self.data();
            for task in data.role_tasks.drain(..) {
                task.abort();
            }
            data.sync_status = RoomSyncStatus::Synced;
            data.drift_ms = 0;
            data.nudging = false;
            let saved = if restore_queue {
                data.saved_queue.take()
            } else {
                None
            };
            (saved, data.guest_wake.take())
        };
        if let Some(wake) = wake {
            wake.notify_waiters();
        }
        if let Some(saved) = saved {
            self.0.player.restore_saved_queue(saved);
        }
        self.0.player.set_director(None);
        self.publish_sync_only();
    }

    pub(crate) fn is_active_guest(&self, turn: u64) -> bool {
        let data = self.data();
        data.generation == turn && data.role == Some(RoomRole::Guest)
    }

    fn guest_notice_host_leads(&self, guest: &Arc<Mutex<GuestState>>) {
        let now = Instant::now();
        {
            let mut g = lock_guest(guest);
            if let Some(last) = g.last_notice
                && now.duration_since(last) < self.0.timing.notice_cooldown
            {
                return;
            }
            g.last_notice = Some(now);
        }
        let host = self
            .data()
            .room
            .as_ref()
            .and_then(|room| member_name(room, Some(&room.host_id)).map(str::to_owned))
            .unwrap_or_default();
        self.emit_notice(RoomNoticeKind::HostLeads { host });
    }

    fn guest_crossfade_sec(&self, pb: &WirePlayback) -> u32 {
        let (mine, mode) = self
            .0
            .settings
            .read(|s| (u32::from(s.crossfade_sec), s.room_crossfade));
        match mode {
            RoomCrossfade::Room => pb.crossfade_sec,
            RoomCrossfade::Mine => mine,
        }
    }

    fn guest_tail_fade_ms(&self, pb: &WirePlayback) -> Option<u64> {
        if !self.0.player.now().playing || !self.is_track_loaded() {
            return None;
        }
        let duration = self.track_duration()?;
        let remaining = duration - self.0.player.position();
        let host_sec = f64::from(pb.crossfade_sec);
        if remaining > host_sec + self.0.timing.tail_slack_sec {
            return None;
        }
        let sec = u64::from(self.guest_crossfade_sec(pb));
        Some(self.0.timing.tail_cut_ms.max(sec * 1000))
    }

    fn guest_follow(&self, turn: u64, guest: &Arc<Mutex<GuestState>>, view: &WireRoomView) {
        if !self.is_active_guest(turn) {
            return;
        }
        let pb = &view.playback;
        self.0.player.room_set_upcoming(pb.next_track.clone());
        let signature = format!(
            "{:?}|{:?}|{}|{}|{}",
            pb.track_urn, pb.status, pb.position_ms, pb.at, pb.rate
        );
        {
            let mut g = lock_guest(guest);
            if g.last_signature == signature {
                return;
            }
            g.last_signature = signature;
        }
        if pb.status == RoomPlaybackStatus::Idle {
            return;
        }
        let (Some(track), Some(track_urn)) = (&pb.track, &pb.track_urn) else {
            return;
        };
        let now = self.0.player.now();
        if (now.rate - pb.rate).abs() > 0.001 {
            self.0.player.room_set_rate(pb.rate);
        }
        let playing = pb.status != RoomPlaybackStatus::Paused;
        let current_urn = self.0.player.current().map(|t| t.urn.clone());
        if current_urn.as_deref() != Some(track_urn.as_str()) {
            self.0.player.set_rate_nudge(1.0);
            {
                let mut g = lock_guest(guest);
                g.nudging = false;
                g.wake.notify_waiters();
            }
            {
                let mut data = self.data();
                data.sync_status = RoomSyncStatus::CatchingUp;
                data.nudging = false;
            }
            self.publish_sync_only();
            let fade_ms = self.guest_tail_fade_ms(pb);
            self.0
                .player
                .room_follow_track(track.clone(), pb.next_track.clone(), playing, fade_ms);
            return;
        }
        let gating = lock_guest(guest).is_gating();
        if now.playing != playing {
            self.0.player.room_set_playing(playing);
        } else if playing && !self.is_track_loaded() && !gating && !self.deck_state().loading {
            self.0.player.room_replay();
        }
        if !playing && self.is_track_loaded() {
            self.0.player.set_rate_nudge(1.0);
            lock_guest(guest).nudging = false;
            self.0.player.room_align(pb.position_ms as f64 / 1000.0);
            let mut data = self.data();
            data.drift_ms = 0;
            data.nudging = false;
            data.sync_status = RoomSyncStatus::Synced;
            drop(data);
            self.publish_sync_only();
            return;
        }
        self.guest_check_drift(guest, true);
    }
}

pub(crate) fn lock_guest(mutex: &Mutex<GuestState>) -> MutexGuard<'_, GuestState> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
