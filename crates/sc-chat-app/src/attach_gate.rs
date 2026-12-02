use sc_chat::{ChatError, ConvId, ConversationKind, MemberState, Millis};
use sc_rpc::RpcError;

use crate::attach::album_cap;
use crate::chat::{Chat, State};
use crate::compose::{ComposeMode, closed};
use crate::error::rpc_error;
use crate::room_sync::RoomAttachAccess;

pub(crate) enum AttachBlock {
    NoMedia,
    Closed,
    Editing,
    Star,
    Paused,
    RoomHostStar,
    RoomDenied,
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
            Self::RoomDenied | Self::Request | Self::Blocked => ChatError::Unavailable,
            Self::NotMember => ChatError::NotMember,
            Self::Muted(until) => ChatError::Muted { until },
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
                Some(RoomAttachAccess::ModsOnly | RoomAttachAccess::Off) | None => {
                    return Some(AttachBlock::RoomDenied);
                }
            }
        }
        None
    }

    pub(crate) fn attach_left(&self, state: &State, conv: ConvId) -> u32 {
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
        album_cap(configured, room).saturating_sub(thread.compose.attached.len() as u32)
    }
}
