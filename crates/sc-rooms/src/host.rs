use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sc_app::Change;
use sc_player::{PlayerEvent, QUEUE_KEY};
use sc_settings::SLICE_KEY as SETTINGS_KEY;
use tokio::sync::Notify;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::{MissedTickBehavior, interval};

use crate::rules::strip_track;
use crate::state::Rooms;
use crate::types::{RoomPlaybackStatus, RoomRole, RoomSyncStatus};
use crate::wire::WirePlaybackUpdate;

pub(crate) struct HostState {
    pub pending: Option<(u64, String)>,
    pub seen_seq: u64,
    pub publish_queued: bool,
    pub last_crossfade: u8,
    pub last_upcoming: Option<String>,
    pub wake: Arc<Notify>,
}

impl Rooms {
    pub(crate) fn attach_host(&self, turn: u64) {
        if !self.is_active_host(turn) {
            return;
        }
        let initial_seq = self.0.player.now().play_seq;
        let initial_crossfade = self.0.settings.read(|s| s.crossfade_sec);
        let initial_upcoming = self.0.player.upcoming().map(|t| t.urn.clone());
        let wake = Arc::new(Notify::new());
        let host = Arc::new(Mutex::new(HostState {
            pending: None,
            seen_seq: initial_seq,
            publish_queued: false,
            last_crossfade: initial_crossfade,
            last_upcoming: initial_upcoming,
            wake: wake.clone(),
        }));

        let weak_gate = self.downgrade();
        let host_gate = host.clone();
        self.0.player.set_start_gate(Some(Arc::new(move |urn| {
            let weak = weak_gate.clone();
            let host = host_gate.clone();
            Box::pin(async move {
                if let Some(rooms) = weak.upgrade() {
                    rooms.host_gate(turn, &host, urn).await;
                }
                None
            })
        })));
        self.0.player.set_room_crossfade(true);

        let player_task = {
            let weak = self.downgrade();
            let host = host.clone();
            let mut events = self.0.player.subscribe();
            self.0.runtime.spawn(async move {
                loop {
                    match events.recv().await {
                        Ok(PlayerEvent::Track(start)) => {
                            let Some(rooms) = weak.upgrade() else {
                                return;
                            };
                            rooms.host_on_track(turn, &host, start.play_seq, &start.track);
                        }
                        Ok(PlayerEvent::Playing(playing)) => {
                            let Some(rooms) = weak.upgrade() else {
                                return;
                            };
                            if !playing && !rooms.is_track_loaded() {
                                let mut h = lock_host(&host);
                                h.pending = None;
                                h.wake.notify_waiters();
                            }
                            rooms.host_schedule_publish(turn, &host);
                        }
                        Ok(PlayerEvent::Seek(_) | PlayerEvent::Speed { .. }) => {
                            let Some(rooms) = weak.upgrade() else {
                                return;
                            };
                            rooms.host_schedule_publish(turn, &host);
                        }
                        Ok(_) => {}
                        Err(RecvError::Lagged(_)) => {
                            let Some(rooms) = weak.upgrade() else {
                                return;
                            };
                            rooms.host_schedule_publish(turn, &host);
                        }
                        Err(RecvError::Closed) => return,
                    }
                }
            })
        };

        let bus_task = {
            let weak = self.downgrade();
            let host = host.clone();
            let mut bus = self.0.app_store.bus().subscribe();
            self.0.runtime.spawn(async move {
                loop {
                    match bus.recv().await {
                        Ok(Change::Slice(slice)) if &*slice.key == QUEUE_KEY => {
                            let Some(rooms) = weak.upgrade() else {
                                return;
                            };
                            let next = rooms.0.player.upcoming().map(|t| t.urn.clone());
                            let changed = {
                                let mut h = lock_host(&host);
                                if h.last_upcoming != next {
                                    h.last_upcoming = next;
                                    true
                                } else {
                                    false
                                }
                            };
                            if changed {
                                rooms.host_schedule_publish(turn, &host);
                            }
                        }
                        Ok(Change::Slice(slice)) if &*slice.key == SETTINGS_KEY => {
                            let Some(rooms) = weak.upgrade() else {
                                return;
                            };
                            let cf = rooms.0.settings.read(|s| s.crossfade_sec);
                            let changed = {
                                let mut h = lock_host(&host);
                                if h.last_crossfade != cf {
                                    h.last_crossfade = cf;
                                    true
                                } else {
                                    false
                                }
                            };
                            if changed {
                                rooms.host_schedule_publish(turn, &host);
                            }
                        }
                        Ok(_) | Err(RecvError::Lagged(_)) => {}
                        Err(RecvError::Closed) => return,
                    }
                }
            })
        };

        let heartbeat_task = {
            let weak = self.downgrade();
            let host = host.clone();
            let delay = self.0.timing.heartbeat;
            self.0.runtime.spawn(async move {
                let mut tick = interval(delay);
                tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
                tick.tick().await;
                loop {
                    tick.tick().await;
                    let Some(rooms) = weak.upgrade() else {
                        return;
                    };
                    if !rooms.is_active_host(turn) {
                        return;
                    }
                    rooms.host_heartbeat(turn, &host);
                }
            })
        };

        let installed = {
            let mut data = self.data();
            if data.generation == turn && data.role == Some(RoomRole::Host) {
                data.host_wake = Some(wake);
                data.role_tasks.push(player_task.abort_handle());
                data.role_tasks.push(bus_task.abort_handle());
                data.role_tasks.push(heartbeat_task.abort_handle());
                true
            } else {
                false
            }
        };
        if !installed {
            player_task.abort();
            bus_task.abort();
            heartbeat_task.abort();
            self.0.player.set_start_gate(None);
            self.0.player.set_room_crossfade(false);
            return;
        }

        self.host_schedule_publish(turn, &host);
    }

    pub(crate) fn detach_host(&self) {
        self.0.player.set_start_gate(None);
        self.0.player.set_room_crossfade(false);
        let wake = {
            let mut data = self.data();
            for task in data.role_tasks.drain(..) {
                task.abort();
            }
            data.waiting_for = 0;
            data.sync_status = RoomSyncStatus::Synced;
            data.host_wake.take()
        };
        if let Some(wake) = wake {
            wake.notify_waiters();
        }
        self.publish_sync_only();
    }

    pub(crate) fn is_active_host(&self, turn: u64) -> bool {
        let data = self.data();
        data.generation == turn && data.role == Some(RoomRole::Host)
    }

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
        self.0.runtime.spawn(async move {
            if let Some(rooms) = weak.upgrade() {
                let _ = rooms.host_send(turn, update).await;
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
        let host = host.clone();
        self.0.runtime.spawn(async move {
            let Some(rooms) = weak.upgrade() else {
                return;
            };
            let _guard = rooms.0.publish_lock.lock().await;
            let skip = {
                let mut h = lock_host(&host);
                h.publish_queued = false;
                h.pending.is_some()
            };
            if skip || !rooms.is_active_host(turn) {
                return;
            }
            let update = rooms.host_current_update();
            let _ = rooms.host_send_locked(turn, update).await;
        });
    }
}

pub(crate) fn lock_host(mutex: &Mutex<HostState>) -> MutexGuard<'_, HostState> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
