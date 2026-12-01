use std::time::Duration;

use sc_app::Change;
use sc_chat_app::STATUS_KEY as CHAT_STATUS_KEY;
use sc_link::{LinkIntent, OPEN_EVENT as LINK_OPEN_EVENT};
use tokio::sync::broadcast::error::RecvError;
use tokio::time::sleep;

use crate::rules::{exit_of, links_open_at, muted_until, normalize_code};
use crate::state::{Rooms, RoomsWeak, stop_task};
use crate::types::{RoomOpenList, RoomPhase};

impl Rooms {
    pub(crate) async fn warm_clock(weak: RoomsWeak, turn: u64, code: String) {
        let samples = match weak.upgrade() {
            Some(rooms) => rooms.0.timing.clock_warmup_samples,
            None => return,
        };
        for _ in 0..samples {
            let Some(rooms) = weak.upgrade() else {
                return;
            };
            if rooms.data().generation != turn {
                return;
            }
            let current_code = rooms
                .data()
                .room
                .as_ref()
                .map_or_else(|| code.clone(), |room| room.code.clone());
            let api = rooms.0.api.clone();
            drop(rooms);
            match api.peek(&current_code).await {
                Ok(timed) => {
                    let Some(rooms) = weak.upgrade() else {
                        return;
                    };
                    if rooms.data().generation != turn {
                        return;
                    }
                    rooms.accept_timed(turn, timed, true, true);
                }
                Err(_) => return,
            }
        }
    }

    pub(crate) async fn poll_loop(weak: RoomsWeak, turn: u64) {
        let mut failures: u32 = 0;
        let mut last_peek = match weak.upgrade() {
            Some(rooms) => rooms.0.clock.now_ms(),
            None => return,
        };
        loop {
            let (code, version, refresh_clock, api) = {
                let Some(rooms) = weak.upgrade() else {
                    return;
                };
                let (code, version) = {
                    let data = rooms.data();
                    if data.generation != turn {
                        return;
                    }
                    let Some(room) = &data.room else {
                        return;
                    };
                    (room.code.clone(), room.version)
                };
                let refresh_clock = rooms.0.clock.now_ms() - last_peek
                    >= rooms.0.timing.clock_refresh.as_millis() as i64;
                (code, version, refresh_clock, rooms.0.api.clone())
            };
            let result = if refresh_clock {
                api.peek(&code).await
            } else {
                api.poll(&code, version).await
            };
            let Some(rooms) = weak.upgrade() else {
                return;
            };
            if rooms.data().generation != turn {
                return;
            }
            match result {
                Ok(timed) => {
                    if refresh_clock {
                        last_peek = rooms.0.clock.now_ms();
                    }
                    failures = 0;
                    let reconnected = {
                        let mut data = rooms.data();
                        if data.phase == RoomPhase::Reconnecting {
                            data.phase = RoomPhase::Live;
                            true
                        } else {
                            false
                        }
                    };
                    rooms.accept_timed(turn, timed, refresh_clock, true);
                    if reconnected {
                        rooms.publish_all();
                    }
                }
                Err(error) => {
                    let was_live = rooms.data().phase == RoomPhase::Live;
                    if let Some(status) = error.status()
                        && let Some(exit) = exit_of(status, error.code().as_deref(), was_live)
                    {
                        rooms.end_session(Some(exit));
                        return;
                    }
                    failures = failures.saturating_add(1);
                    let delay = {
                        let mut data = rooms.data();
                        if data.generation != turn {
                            return;
                        }
                        data.phase = RoomPhase::Reconnecting;
                        rooms.0.timing.backoff(failures)
                    };
                    rooms.publish_all();
                    drop(rooms);
                    sleep(delay).await;
                }
            }
        }
    }

    pub(crate) fn arm_handoff_clear(&self, turn: u64) {
        let weak = self.downgrade();
        let delay = self.0.timing.handoff_banner;
        let task = self.0.runtime.spawn(async move {
            sleep(delay).await;
            let Some(rooms) = weak.upgrade() else {
                return;
            };
            let changed = {
                let mut data = rooms.data();
                if data.generation != turn || data.chat.handoff.is_none() {
                    false
                } else {
                    data.chat.handoff = None;
                    true
                }
            };
            if changed {
                rooms.publish_chat();
            }
        });
        let mut data = self.data();
        stop_task(&mut data.handoff_task);
        if data.generation == turn {
            data.handoff_task = Some(task.abort_handle());
        } else {
            task.abort();
        }
    }

    pub(crate) fn arm_expiry_timer(&self, turn: u64) {
        let next_ms = {
            let data = self.data();
            let Some(room) = &data.room else {
                return;
            };
            let now = data.clock.server_time(self.0.clock.now_ms()).round() as i64;
            let mut soonest: Option<i64> = None;
            for mute in &room.muted {
                if mute.until_ms > now {
                    soonest = Some(soonest.map_or(mute.until_ms, |v| v.min(mute.until_ms)));
                }
            }
            if let Some(self_id) = data.self_id.as_deref() {
                let open_at = links_open_at(room, Some(self_id));
                if open_at > now {
                    soonest = Some(soonest.map_or(open_at, |v| v.min(open_at)));
                }
                if let Some(until) = muted_until(room, Some(self_id), now) {
                    soonest = Some(soonest.map_or(until, |v| v.min(until)));
                }
            }
            soonest.map(|at| (at - now).max(1) as u64)
        };
        let mut data = self.data();
        stop_task(&mut data.expiry_task);
        if data.generation != turn {
            return;
        }
        if let Some(ms) = next_ms {
            let weak = self.downgrade();
            let task = self.0.runtime.spawn(async move {
                sleep(Duration::from_millis(ms.saturating_add(50))).await;
                let Some(rooms) = weak.upgrade() else {
                    return;
                };
                if rooms.data().generation != turn {
                    return;
                }
                rooms.publish_all();
                rooms.arm_expiry_timer(turn);
            });
            data.expiry_task = Some(task.abort_handle());
        }
    }

    pub(crate) fn start_watchers(&self) {
        let weak_auth = self.downgrade();
        let mut token_rx = self.0.auth.token();
        let auth_task = self.0.runtime.spawn(async move {
            while token_rx.changed().await.is_ok() {
                let next_token = token_rx.borrow().clone();
                let Some(rooms) = weak_auth.upgrade() else {
                    return;
                };
                rooms.on_auth_changed(next_token).await;
            }
        });

        let weak_bus = self.downgrade();
        let mut bus_rx = self.0.app_store.bus().subscribe();
        let bus_task = self.0.runtime.spawn(async move {
            loop {
                match bus_rx.recv().await {
                    Ok(Change::Event(event)) if &*event.name == LINK_OPEN_EVENT => {
                        if let Ok(LinkIntent::Invite { token }) =
                            serde_json::from_value::<LinkIntent>((*event.payload).clone())
                            && let Some(code) = normalize_code(&token)
                            && let Some(rooms) = weak_bus.upgrade()
                        {
                            let runtime = rooms.0.runtime.clone();
                            let weak = rooms.downgrade();
                            runtime.spawn(async move {
                                if let Some(rooms) = weak.upgrade() {
                                    let _ = rooms.join(&code).await;
                                }
                            });
                        }
                    }
                    Ok(Change::Slice(slice)) if &*slice.key == CHAT_STATUS_KEY => {
                        if let Some(rooms) = weak_bus.upgrade() {
                            rooms.on_chat_status_changed();
                        } else {
                            return;
                        }
                    }
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return,
                }
            }
        });

        {
            let mut data = self.data();
            data.watcher_tasks.push(auth_task.abort_handle());
            data.watcher_tasks.push(bus_task.abort_handle());
        }
        self.start_chat_watcher();
    }

    async fn on_auth_changed(&self, next_token: Option<String>) {
        let should_leave = {
            let data = self.data();
            next_token.is_none()
                || (data.phase != RoomPhase::Idle && data.session_token != next_token)
        };
        let old_code = if should_leave {
            self.end_session(None)
        } else {
            None
        };
        let reset_state = next_token.is_none() || should_leave;
        let reset_open = {
            let mut data = self.data();
            if reset_state {
                data.error = None;
                data.clock.reset();
            }
            let open_changed =
                next_token.is_none() || should_leave || data.open_token != next_token;
            if open_changed {
                data.open_generation += 1;
                stop_task(&mut data.open_task);
                data.open = RoomOpenList::default();
                data.open_token = None;
            }
            open_changed
        };
        if reset_state {
            self.publish_all();
        }
        if reset_open {
            self.publish_open();
        }
        if let Some(code) = old_code {
            let _ = self.0.api.leave(&code).await;
        }
    }
}
