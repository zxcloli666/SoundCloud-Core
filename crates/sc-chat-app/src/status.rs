use sc_chat::{ChatPhase, DeviceId, HistoryGate, KeyStorage, Tier, UserId};
use sc_chat_runtime::{DeviceLimit, ResetPlan, Status};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::badge::{ChatBadge, state_of};
use crate::caps::ChatCaps;
use crate::chat::{Chat, State};
use crate::gate::{ChatGate, gate_of, shown};
use crate::login::ChatLogin;
use crate::nav::ChatNav;

const CHECKING_AFTER_MS: u64 = 1_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatState {
    pub phase: ChatPhase,
    pub gate: ChatGate,
    pub shown: bool,
    pub login: ChatLogin,
    pub user: Option<UserId>,
    pub device: Option<DeviceId>,
    pub tier: Option<Tier>,
    pub online: bool,
    pub send_paused: bool,
    pub history: HistoryGate,
    pub key_storage: KeyStorage,
    pub reset_plan: ResetPlan,
    pub device_limit: Option<DeviceLimit>,
    pub checking: bool,
    pub nav: ChatNav,
}

impl Default for ChatState {
    fn default() -> Self {
        Self {
            phase: ChatPhase::Off,
            gate: ChatGate::Off,
            shown: false,
            login: ChatLogin::default(),
            user: None,
            device: None,
            tier: None,
            online: false,
            send_paused: false,
            history: HistoryGate::default(),
            key_storage: KeyStorage::Os,
            reset_plan: ResetPlan::InPlace,
            device_limit: None,
            checking: false,
            nav: ChatNav::default(),
        }
    }
}

impl ChatState {
    fn of(status: &Status, state: &State, signed_in: bool) -> Self {
        let chat = &status.chat;
        let known = status.config.is_some();
        let enabled = status.config.as_ref().is_some_and(|config| config.enabled)
            && chat.phase != ChatPhase::Off;
        Self {
            phase: chat.phase,
            gate: gate_of(
                enabled,
                chat.phase,
                status.device_limit.is_some(),
                signed_in,
            ),
            shown: shown(enabled, known, chat.phase, signed_in),
            login: state.login.clone(),
            user: chat.user_id.clone(),
            device: chat.device_id,
            tier: chat.tier,
            online: chat.online,
            send_paused: chat.send_paused,
            history: chat.history.clone(),
            key_storage: chat.key_storage,
            reset_plan: status.reset_plan,
            device_limit: status.device_limit,
            checking: state.checking,
            nav: state.nav.clone(),
        }
    }
}

impl Chat {
    pub(crate) fn status_changed(&self, status: &Status) {
        self.note_account(status);
        self.note_checking(status.checking);
        self.publish(status);
        self.set_settings(status.settings.as_ref());
        self.blocked_changed(status);
        self.publish_typing();
        self.republish_compose();
    }

    pub(crate) fn republish(&self) {
        let status = self.0.status.borrow().clone();
        self.publish(&status);
    }

    fn publish(&self, status: &Status) {
        let signed_in = self.0.token.borrow().is_some();
        let slices = &self.0.slices;
        let (view, push) = {
            let mut state = self.state();
            let view = ChatState::of(status, &state, signed_in);
            let badge = state_of(&status.chat);
            let push = (state.pushed != badge).then_some(badge);
            state.pushed = badge;
            (view, push)
        };
        if slices.status.read(|current| *current != view) {
            slices.status.set(view);
        }
        let caps = status.config.as_ref().map(ChatCaps::of);
        if slices.config.read(|current| *current != caps) {
            slices.config.set(caps);
        }
        let badge = ChatBadge::of(&status.chat);
        if slices.badge.read(|current| *current != badge) {
            slices.badge.set(badge);
        }
        if let Some(badge) = push {
            self.0.badge_port.set(badge);
        }
    }

    fn note_account(&self, status: &Status) {
        let up = self.0.runtime.core().is_some() && status.chat.phase == ChatPhase::Ready;
        let user = status.chat.user_id.clone();
        let (switched, moved) = {
            let mut state = self.state();
            let switched = state.user.is_some() && user.is_some() && state.user != user;
            let moved = up != state.up;
            if user.is_some() {
                state.user = user;
            }
            state.up = up;
            if up && moved {
                state.loading = true;
            }
            (switched, moved)
        };
        if switched {
            self.forget_account();
            self.forget_part_b();
        }
        if switched || moved {
            self.0.refresh.notify_one();
        }
        if up && moved {
            self.bring_up();
        }
    }

    fn note_checking(&self, raw: bool) {
        let turn = {
            let mut state = self.state();
            if raw == state.solving {
                return;
            }
            state.solving = raw;
            state.checking_turn += 1;
            if !raw {
                state.checking = false;
                return;
            }
            state.checking_turn
        };
        let weak = self.weak();
        let clock = self.0.clock.clone();
        self.0.handle.spawn(async move {
            clock.sleep(CHECKING_AFTER_MS).await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let chat = Chat(inner);
            let still = chat.0.status.borrow().checking;
            {
                let mut state = chat.state();
                if state.checking_turn != turn || !still {
                    return;
                }
                state.checking = true;
            }
            chat.republish();
        });
    }
}
