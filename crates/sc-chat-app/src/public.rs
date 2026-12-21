use std::collections::HashMap;

use sc_chat::{ChatError, ChatResult, ConvId, MemberRole, Millis, Newcomer, PublicOpened, UserId};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::chat::Chat;

pub(crate) const NEWCOMER_WINDOW_MS: Millis = 10 * 60_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum PublicAction {
    Ban {
        reason: Option<String>,
    },
    Unban,
    Mute {
        seconds: u32,
        reason: Option<String>,
    },
    Unmute,
    Moderator {
        on: bool,
    },
    SlowMode {
        seconds: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum ChatPublicGate {
    Muted { until: Option<Millis> },
    Off,
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct PublicSanction {
    pub muted_until: Option<Millis>,
    pub banned: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatPublic {
    pub id: Option<ConvId>,
    pub online: u32,
    pub role: Option<MemberRole>,
    pub slow_mode_s: u32,
    pub muted_until: Option<Millis>,
    pub mute_reason: Option<String>,
    pub newcomer_until: Option<Millis>,
    pub newcomer_body_max: Option<u32>,
    pub next_send_at: Option<Millis>,
    pub gate: Option<ChatPublicGate>,
    pub sanctions: HashMap<UserId, PublicSanction>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct PublicRoom {
    pub(crate) id: ConvId,
    pub(crate) online: u32,
    pub(crate) muted_until: Option<Millis>,
    pub(crate) mute_reason: Option<String>,
    pub(crate) newcomer_until: Option<Millis>,
    pub(crate) newcomer_max: Option<u32>,
    pub(crate) next_send_at: Option<Millis>,
    pub(crate) sanctions: HashMap<UserId, PublicSanction>,
    pub(crate) turn: u64,
}

impl PublicRoom {
    pub(crate) fn newcomer(&self, now: Millis) -> Option<Newcomer> {
        let body_max = self.newcomer_max?;
        if self.newcomer_until.is_some_and(|until| until <= now) {
            return None;
        }
        Some(Newcomer {
            until: self.newcomer_until,
            body_max,
        })
    }

    fn next_change(&self, now: Millis) -> Option<Millis> {
        [self.muted_until, self.newcomer_until, self.next_send_at]
            .into_iter()
            .flatten()
            .filter(|at| *at > now)
            .min()
    }
}

impl Chat {
    pub(crate) async fn public_open(&self) -> Result<ConvId, sc_rpc::RpcError> {
        let opened = match self.0.runtime.open_public().await {
            Ok(opened) => opened,
            Err(err) => {
                let offset = self.0.runtime.api().channel().offset_ms();
                let gate = match &err {
                    ChatError::Muted { until } => ChatPublicGate::Muted {
                        until: Some(until - offset),
                    },
                    ChatError::Disabled => ChatPublicGate::Off,
                    _ => ChatPublicGate::Failed,
                };
                self.state().public_gate = Some(gate);
                self.publish_public();
                return Err(crate::error::rpc_error(err));
            }
        };
        let id = opened.conversation.id;
        self.adopt_public(opened);
        self.open_thread(id).await?;
        self.arm_public(id);
        self.publish_public();
        Ok(id)
    }

    fn adopt_public(&self, opened: PublicOpened) {
        let offset = self.0.runtime.api().channel().offset_ms();
        let local = |at: Millis| at - offset;
        let mut state = self.state();
        let (turn, sanctions) = state
            .public_room
            .as_ref()
            .map_or((0, HashMap::new()), |room| {
                (room.turn, room.sanctions.clone())
            });
        state.public_gate = None;
        state.public_room = Some(PublicRoom {
            id: opened.conversation.id,
            online: opened.online,
            muted_until: opened.mute.as_ref().map(|mute| local(mute.until)),
            mute_reason: opened.mute.and_then(|mute| mute.reason),
            newcomer_until: opened
                .newcomer
                .as_ref()
                .and_then(|newcomer| newcomer.until.map(local)),
            newcomer_max: opened.newcomer.map(|newcomer| newcomer.body_max),
            next_send_at: None,
            sanctions,
            turn,
        });
        state.public = Some(opened.conversation);
    }

    pub(crate) async fn public_moderate(
        &self,
        user: UserId,
        action: PublicAction,
    ) -> ChatResult<()> {
        let runtime = &self.0.runtime;
        match action {
            PublicAction::Ban { reason } => {
                runtime.public_ban(&user, reason).await?;
                self.note_sanction(&user, |s| s.banned = true);
                Ok(())
            }
            PublicAction::Unban => {
                runtime.public_unban(&user).await?;
                self.note_sanction(&user, |s| s.banned = false);
                Ok(())
            }
            PublicAction::Mute { seconds, reason } => {
                let until = runtime.public_mute(&user, seconds, reason).await?;
                let offset = runtime.api().channel().offset_ms();
                self.note_sanction(&user, |s| s.muted_until = Some(until - offset));
                Ok(())
            }
            PublicAction::Unmute => {
                runtime.public_unmute(&user).await?;
                self.note_sanction(&user, |s| s.muted_until = None);
                Ok(())
            }
            PublicAction::Moderator { on } => {
                runtime.public_moderator(&user, on).await?;
                let id = self.state().public_room.as_ref().map(|room| room.id);
                if let Some(id) = id {
                    self.load_members(id).await;
                }
                Ok(())
            }
            PublicAction::SlowMode { seconds } => {
                let id = self.state().public_room.as_ref().map(|room| room.id);
                let Some(id) = id else {
                    return Err(ChatError::NotFound);
                };
                let summary = runtime.public_slow_mode(id, seconds).await?;
                {
                    let mut state = self.state();
                    if let Some(thread) = state.threads.get_mut(&id) {
                        thread.summary = Some(summary);
                    }
                }
                self.publish_public();
                self.publish_compose(id);
                Ok(())
            }
        }
    }

    fn note_sanction(&self, user: &str, update: impl FnOnce(&mut PublicSanction)) {
        {
            let mut state = self.state();
            if let Some(room) = state.public_room.as_mut() {
                let entry = room.sanctions.entry(user.to_owned()).or_default();
                update(entry);
                if !entry.banned && entry.muted_until.is_none() {
                    room.sanctions.remove(user);
                }
            }
        }
        self.publish_public();
    }

    pub(crate) fn arm_public(&self, conv: ConvId) {
        let now = self.0.clock.now_ms();
        let (turn, next) = {
            let mut state = self.state();
            let Some(room) = state.public_room.as_mut().filter(|room| room.id == conv) else {
                return;
            };
            room.turn += 1;
            (room.turn, room.next_change(now))
        };
        self.publish_public();
        let Some(next) = next else {
            return;
        };
        let weak = self.weak();
        let clock = self.0.clock.clone();
        self.0.handle.spawn(async move {
            clock
                .sleep(u64::try_from(next - clock.now_ms()).unwrap_or(0))
                .await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let chat = Chat(inner);
            let current = chat.state().public_room.as_ref().map(|room| room.turn);
            if current == Some(turn) {
                chat.publish_compose(conv);
                chat.arm_public(conv);
            }
        });
    }

    pub(crate) fn publish_public(&self) {
        if !self.drawing() {
            return;
        }
        let state = self.state();
        let view = match &state.public_room {
            Some(room) => {
                let summary = state
                    .threads
                    .get(&room.id)
                    .and_then(|thread| thread.summary.as_ref())
                    .or(state.public.as_ref());
                ChatPublic {
                    id: Some(room.id),
                    online: room.online,
                    role: summary.map(|summary| summary.role),
                    slow_mode_s: summary.map_or(0, |summary| summary.slow_mode_s),
                    muted_until: room.muted_until,
                    mute_reason: room.mute_reason.clone(),
                    newcomer_until: room.newcomer_until,
                    newcomer_body_max: room.newcomer_max,
                    next_send_at: room.next_send_at,
                    gate: state.public_gate.clone(),
                    sanctions: room.sanctions.clone(),
                }
            }
            None => ChatPublic {
                gate: state.public_gate.clone(),
                ..ChatPublic::default()
            },
        };
        let slice = &self.0.slices.public;
        if slice.read(|current| *current != view) {
            slice.set(view);
        }
    }

    pub(crate) fn forget_public(&self) {
        {
            let mut state = self.state();
            state.public_room = None;
            state.public_gate = None;
        }
        self.publish_public();
    }
}
