use sc_chat::{ChatError, ConvId, ConversationKind, MemberState, Millis};
use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::attach::album_cap;
use crate::chat::{Chat, State};
use crate::compose::{ComposeMode, closed};
use crate::error::rpc_error;
use crate::room_sync::RoomAttachAccess;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatAttachGate {
    #[default]
    Hidden,
    Open,
    Locked,
    Paused,
    RoomHost,
    RoomMods,
    RoomOff,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatAttachError {
    Gate {
        gate: ChatAttachGate,
        room_host: bool,
    },
    Error(ChatError),
}

pub(crate) enum AttachBlock {
    NoMedia,
    Closed,
    Editing,
    Star,
    Paused,
    RoomHostStar,
    RoomMods,
    RoomOff,
    NotMember,
    Request,
    Blocked,
    Muted(Millis),
}

impl AttachBlock {
    pub(crate) fn chat_error(self) -> ChatError {
        match self {
            Self::NoMedia => ChatError::NotReady,
            Self::Closed | Self::Editing => ChatError::Invalid,
            Self::Star => ChatError::MediaStarRequired,
            Self::Paused => ChatError::MediaUploadsPaused,
            Self::RoomHostStar => ChatError::RoomStarRequired,
            Self::RoomMods | Self::RoomOff | Self::Request | Self::Blocked => {
                ChatError::Unavailable
            }
            Self::NotMember => ChatError::NotMember,
            Self::Muted(until) => ChatError::Muted { until },
        }
    }

    pub(crate) fn gate(&self) -> Option<ChatAttachGate> {
        match self {
            Self::Star => Some(ChatAttachGate::Locked),
            Self::Paused => Some(ChatAttachGate::Paused),
            Self::RoomHostStar => Some(ChatAttachGate::RoomHost),
            _ => None,
        }
    }

    pub(crate) fn attach_error(self, room_host: bool) -> ChatAttachError {
        match self.gate() {
            Some(gate) => ChatAttachError::Gate { gate, room_host },
            None => ChatAttachError::Error(self.chat_error()),
        }
    }

    pub(crate) fn rpc_error(self) -> RpcError {
        match self {
            Self::Closed => closed(),
            Self::Editing => RpcError::new("editing", "attachments can not join an edit"),
            other => rpc_error(other.chat_error()),
        }
    }
}

impl Chat {
    pub(crate) fn attach_gate(&self, conv: ConvId) -> Result<(), RpcError> {
        let state = self.state();
        match self.attach_block(&state, conv) {
            Some(block) => Err(block.rpc_error()),
            None => Ok(()),
        }
    }

    pub(crate) fn attach_gate_typed(&self, conv: ConvId) -> Result<(), ChatAttachError> {
        let state = self.state();
        let room_host = state.room_hosts.contains(&conv);
        match self.attach_block(&state, conv) {
            Some(block) => Err(block.attach_error(room_host)),
            None => Ok(()),
        }
    }

    pub(crate) fn attach_block(&self, state: &State, conv: ConvId) -> Option<AttachBlock> {
        let Some(media) = self.0.runtime.config().map(|config| config.media) else {
            return Some(AttachBlock::NoMedia);
        };
        let Some(thread) = state.threads.get(&conv) else {
            return Some(AttachBlock::Closed);
        };
        if thread.compose.mode == ComposeMode::Edit {
            return Some(AttachBlock::Editing);
        }
        let now = self.0.clock.now_ms();
        if let Some(summary) = &thread.summary {
            if summary.state == MemberState::Invited {
                return Some(AttachBlock::Request);
            }
            if summary.state != MemberState::Active {
                return Some(AttachBlock::NotMember);
            }
            if summary.kind == ConversationKind::Direct
                && summary
                    .peer
                    .as_ref()
                    .is_some_and(|peer| self.0.status.borrow().blocked.contains(&peer.id))
            {
                return Some(AttachBlock::Blocked);
            }
            if summary.kind == ConversationKind::Public
                && let Some(until) = state
                    .public_room
                    .as_ref()
                    .and_then(|room| room.muted_until)
                    .filter(|until| *until > now)
            {
                return Some(AttachBlock::Muted(until));
            }
            if summary.kind == ConversationKind::Room
                && let Some(until) = state
                    .room_gates
                    .get(&conv)
                    .and_then(|gate| gate.muted_until)
                    .filter(|until| *until > now)
            {
                return Some(AttachBlock::Muted(until));
            }
        }
        if !media.star {
            return Some(AttachBlock::Star);
        }
        if !media.uploads {
            return Some(AttachBlock::Paused);
        }
        if thread
            .summary
            .as_ref()
            .is_some_and(|summary| summary.kind == ConversationKind::Room)
        {
            match state.room_gates.get(&conv).map(|gate| gate.access) {
                Some(RoomAttachAccess::Open) => {}
                Some(RoomAttachAccess::HostStar) => return Some(AttachBlock::RoomHostStar),
                Some(RoomAttachAccess::ModsOnly) => return Some(AttachBlock::RoomMods),
                Some(RoomAttachAccess::Off) | None => return Some(AttachBlock::RoomOff),
            }
        }
        None
    }

    pub(crate) fn attach_cap(&self, state: &State, conv: ConvId) -> u32 {
        let Some(thread) = state.threads.get(&conv) else {
            return 0;
        };
        let room = thread
            .summary
            .as_ref()
            .is_some_and(|summary| summary.kind == ConversationKind::Room);
        let configured = self
            .0
            .runtime
            .config()
            .map(|config| match room {
                true => config.media.limits.room_album_max,
                false => config.media.limits.album_max,
            })
            .unwrap_or(0);
        album_cap(configured, room)
    }

    pub(crate) fn attach_left(&self, state: &State, conv: ConvId) -> u32 {
        let Some(thread) = state.threads.get(&conv) else {
            return 0;
        };
        let used = thread.compose.attached.len() as u32 + thread.compose.preparing;
        self.attach_cap(state, conv).saturating_sub(used)
    }

    pub(crate) fn compose_attach_state(
        &self,
        state: &State,
        conv: ConvId,
    ) -> (ChatAttachGate, u32, u32, bool, bool) {
        let max = self.attach_cap(state, conv);
        let left = self.attach_left(state, conv);
        let room_host = state.room_hosts.contains(&conv);
        let gate = match self.attach_block(state, conv) {
            None => ChatAttachGate::Open,
            Some(AttachBlock::Star) => ChatAttachGate::Locked,
            Some(AttachBlock::Paused) => ChatAttachGate::Paused,
            Some(AttachBlock::RoomHostStar) => ChatAttachGate::RoomHost,
            Some(AttachBlock::RoomMods) => ChatAttachGate::RoomMods,
            Some(AttachBlock::RoomOff) => ChatAttachGate::RoomOff,
            Some(
                AttachBlock::NoMedia
                | AttachBlock::Closed
                | AttachBlock::Editing
                | AttachBlock::NotMember
                | AttachBlock::Request
                | AttachBlock::Blocked
                | AttachBlock::Muted(_),
            ) => ChatAttachGate::Hidden,
        };
        let full = gate == ChatAttachGate::Open && left == 0;
        (gate, max, left, full, room_host)
    }
}
