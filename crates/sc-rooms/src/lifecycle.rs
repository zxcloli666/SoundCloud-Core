use sc_api::ApiError;

use crate::api::TimedView;
use crate::changes::collect_member_notices;
use crate::chat_state;
use crate::rules::{RoomChange, is_host, room_changes};
use crate::state::{Rooms, stop_task};
use crate::text::redact_code;
use crate::types::{
    RoomChatState, RoomError, RoomExit, RoomHandoff, RoomNoticeKind, RoomPhase, RoomRole,
    RoomState, RoomSyncStatus,
};

impl Rooms {
    pub(crate) async fn enter<F, Fut>(
        &self,
        open: F,
        map_error: fn(&ApiError) -> RoomError,
    ) -> Result<RoomState, RoomError>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<TimedView, ApiError>>,
    {
        let entered_token = self.current_token();
        let old_code = self.end_session(None);
        let turn = {
            let mut data = self.data();
            data.generation += 1;
            data.phase = RoomPhase::Connecting;
            data.session_token = entered_token.clone();
            data.error = None;
            data.generation
        };
        self.publish_all();

        if let Some(code) = old_code {
            let _ = self.0.api.leave(&code).await;
        }
        if self.data().generation != turn {
            return Ok(self.state());
        }

        let timed = match open().await {
            Ok(timed) => timed,
            Err(error) => {
                let kind = map_error(&error);
                let mut data = self.data();
                if data.generation == turn {
                    data.phase = RoomPhase::Idle;
                    data.session_token = None;
                    data.error = Some(kind);
                }
                drop(data);
                self.publish_all();
                return Err(kind);
            }
        };

        let self_id = self.self_id();
        let role = if is_host(&timed.view, self_id.as_deref()) {
            RoomRole::Host
        } else {
            RoomRole::Guest
        };
        let code = timed.view.code.clone();
        let stale = {
            let mut data = self.data();
            if data.generation != turn || self.current_token() != entered_token {
                true
            } else {
                data.clock.reset();
                data.clock
                    .record(timed.sent_at, timed.received_at, timed.view.server_now);
                data.phase = RoomPhase::Live;
                data.self_id = self_id;
                data.session_token = entered_token;
                data.role = Some(role);
                data.room = Some(timed.view.clone());
                data.sync_status = RoomSyncStatus::Synced;
                data.waiting_for = 0;
                data.drift_ms = 0;
                data.nudging = false;
                data.suggestions.clear();
                data.auto_queued.clear();
                data.error = None;
                data.chat.exit = None;
                data.chat.handoff = None;
                false
            }
        };
        if stale {
            let _ = self.0.api.leave(&code).await;
            return Ok(self.state());
        }
        let _ = self.0.view_tx.send(Some(timed.view.clone()));
        tracing::info!(room = %redact_code(&code), ?role, "[Rooms] entered room");

        match role {
            RoomRole::Host => self.attach_host(turn),
            RoomRole::Guest => self.attach_guest(turn),
        }
        if self.data().generation != turn {
            let _ = self.0.api.leave(&code).await;
            return Ok(self.state());
        }
        self.arm_expiry_timer(turn);
        self.publish_all();
        self.sync_chat();

        let warm_weak = self.downgrade();
        let warm_code = code.clone();
        let warm_task = self.0.runtime.spawn(async move {
            Rooms::warm_clock(warm_weak, turn, warm_code).await;
        });
        let poll_weak = self.downgrade();
        let poll_task = self.0.runtime.spawn(async move {
            Rooms::poll_loop(poll_weak, turn).await;
        });
        {
            let mut data = self.data();
            if data.generation == turn {
                stop_task(&mut data.warm_task);
                stop_task(&mut data.poll_task);
                data.warm_task = Some(warm_task.abort_handle());
                data.poll_task = Some(poll_task.abort_handle());
            } else {
                warm_task.abort();
                poll_task.abort();
            }
        }

        Ok(self.state())
    }

    pub(crate) fn end_session(&self, exit: Option<RoomExit>) -> Option<String> {
        let (old_code, old_role, with_chat, was_guest, host_wake, guest_wake) = {
            let mut data = self.data();
            data.generation += 1;
            stop_task(&mut data.poll_task);
            stop_task(&mut data.warm_task);
            stop_task(&mut data.chat_retry_task);
            stop_task(&mut data.handoff_task);
            stop_task(&mut data.expiry_task);
            let old_code = data.room.take().map(|room| room.code);
            let old_role = data.role.take();
            let with_chat = data.chat.code.is_some();
            let was_guest = old_role == Some(RoomRole::Guest);
            let host_wake = data.host_wake.take();
            let guest_wake = data.guest_wake.take();
            data.phase = RoomPhase::Idle;
            data.self_id = None;
            data.session_token = None;
            data.sync_status = RoomSyncStatus::Synced;
            data.waiting_for = 0;
            data.drift_ms = 0;
            data.nudging = false;
            data.suggestions.clear();
            data.auto_queued.clear();
            data.chat_failures = 0;
            data.chat.handoff = None;
            if let Some(reason) = exit {
                data.chat = chat_state::exited(&data.chat, reason);
            } else {
                data.chat = RoomChatState::default();
            }
            (
                old_code, old_role, with_chat, was_guest, host_wake, guest_wake,
            )
        };

        if let Some(wake) = host_wake {
            wake.notify_waiters();
        }
        if let Some(wake) = guest_wake {
            wake.notify_waiters();
        }
        let _ = self.0.view_tx.send(None);
        match old_role {
            Some(RoomRole::Host) => {
                self.detach_host();
                let saved = self.data().saved_queue.take();
                if let Some(saved) = saved {
                    self.0.player.restore_saved_queue(saved);
                }
            }
            Some(RoomRole::Guest) => self.detach_guest(true),
            None => {}
        }

        self.publish_all();
        if let Some(reason) = exit {
            match reason {
                RoomExit::Ended if with_chat || was_guest => {
                    self.emit_notice(RoomNoticeKind::RoomEnded {
                        had_chat: with_chat,
                    });
                }
                RoomExit::Kicked => self.emit_notice(RoomNoticeKind::Kicked),
                RoomExit::Evicted => self.emit_notice(RoomNoticeKind::Evicted),
                RoomExit::Ended => {}
            }
        }
        old_code
    }

    pub(crate) fn accept_timed(
        &self,
        turn: u64,
        timed: TimedView,
        sample_clock: bool,
        follow: bool,
    ) {
        let mut notices = Vec::new();
        let mut role_switch: Option<RoomRole> = None;
        let mut handoff_banner: Option<RoomHandoff> = None;

        let accepted = {
            let mut data = self.data();
            if data.generation != turn || data.phase == RoomPhase::Idle {
                return;
            }
            if sample_clock {
                data.clock
                    .record(timed.sent_at, timed.received_at, timed.view.server_now);
            }
            let Some(previous) = data.room.clone() else {
                return;
            };
            if timed.view.version < previous.version {
                return;
            }
            if previous.code != timed.view.code && !follow {
                return;
            }
            let self_id = data.self_id.clone();
            let now = data.clock.server_time(self.0.clock.now_ms()).round() as i64;

            collect_member_notices(&previous, &timed.view, self_id.as_deref(), &mut notices);
            for change in room_changes(&previous, &timed.view, self_id.as_deref(), now) {
                if let RoomChange::Handoff {
                    host_id,
                    name,
                    mine,
                } = change
                {
                    let was_host = self_id.as_deref() == Some(previous.host_id.as_str());
                    if mine != was_host {
                        let next_role = if mine {
                            RoomRole::Host
                        } else {
                            RoomRole::Guest
                        };
                        data.role = Some(next_role);
                        role_switch = Some(next_role);
                    }
                    let banner = RoomHandoff {
                        host_id,
                        name,
                        mine,
                        at: self.0.clock.now_ms(),
                    };
                    data.chat.handoff = Some(banner.clone());
                    handoff_banner = Some(banner);
                    if mine {
                        notices.push(RoomNoticeKind::YouLead);
                    }
                }
            }
            data.room = Some(timed.view.clone());
            true
        };

        if !accepted || self.data().generation != turn {
            return;
        }
        if let Some(next_role) = role_switch {
            match next_role {
                RoomRole::Host => {
                    self.detach_guest(false);
                    if self.is_active_host(turn) {
                        self.attach_host(turn);
                    }
                }
                RoomRole::Guest => {
                    self.detach_host();
                    if self.is_active_guest(turn) {
                        self.attach_guest(turn);
                    }
                }
            }
        }
        if self.data().generation != turn {
            return;
        }
        if handoff_banner.is_some() {
            self.arm_handoff_clear(turn);
        }
        let _ = self.0.view_tx.send(Some(timed.view));
        self.0.room_notify.notify_waiters();
        self.arm_expiry_timer(turn);
        self.publish_all();
        self.sync_chat();
        for kind in notices {
            self.emit_notice(kind);
        }
    }
}
