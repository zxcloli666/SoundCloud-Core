use crate::api::TimedView;
use crate::changes::collect_member_notices;
use crate::rules::{RoomChange, room_changes};
use crate::state::Rooms;
use crate::types::{RoomHandoff, RoomNoticeKind, RoomPhase, RoomRole};

impl Rooms {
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
