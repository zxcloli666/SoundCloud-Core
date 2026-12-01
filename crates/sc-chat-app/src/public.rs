use sc_chat::{ChatResult, ConvId, MemberRole, Millis, Newcomer, PublicOpened, UserId};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::chat::Chat;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", tag = "kind")]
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

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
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
        let opened = self
            .0
            .runtime
            .open_public()
            .await
            .map_err(crate::error::rpc_error)?;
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
        let turn = state.public_room.as_ref().map_or(0, |room| room.turn);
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
            PublicAction::Ban { reason } => runtime.public_ban(&user, reason).await,
            PublicAction::Unban => runtime.public_unban(&user).await,
            PublicAction::Mute { seconds, reason } => runtime
                .public_mute(&user, seconds, reason)
                .await
                .map(|_| ()),
            PublicAction::Unmute => runtime.public_unmute(&user).await,
            PublicAction::Moderator { on } => runtime.public_moderator(&user, on).await,
            PublicAction::SlowMode { seconds } => {
                let id = self.state().public_room.as_ref().map(|room| room.id);
                let Some(id) = id else {
                    return Err(sc_chat::ChatError::NotFound);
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
        let wait = u64::try_from(next - now).unwrap_or(0);
        self.0.handle.spawn(async move {
            clock.sleep(wait).await;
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
        let view = {
            let state = self.state();
            match &state.public_room {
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
                    }
                }
                None => ChatPublic::default(),
            }
        };
        let slice = &self.0.slices.public;
        if slice.read(|current| *current != view) {
            slice.set(view);
        }
    }

    pub(crate) fn forget_public(&self) {
        self.state().public_room = None;
        self.publish_public();
    }
}
