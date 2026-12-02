use sc_chat::ConvId;

use crate::types::{RoomChatLink, RoomChatState, RoomExit};

const RETRY_MS: u64 = 15_000;
const NOT_MEMBER_RETRY_MS: u64 = 1_500;
const RETRY_MAX_MS: u64 = 120_000;
const RETRY_MAX_DOUBLINGS: u32 = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomChatWish {
    pub code: String,
    pub chat_id: Option<ConvId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoomChatStep {
    None,
    Open { code: String },
    Move { code: String },
    Clear,
}

pub fn retry_delay(code: Option<&str>, retry_ms: Option<u64>, failures: u32) -> u64 {
    let base = if code == Some("not_member") {
        NOT_MEMBER_RETRY_MS
    } else {
        retry_ms.unwrap_or(RETRY_MS).max(NOT_MEMBER_RETRY_MS)
    };
    let mult = 1u64
        .checked_shl(failures.min(RETRY_MAX_DOUBLINGS))
        .unwrap_or(u64::MAX);
    base.saturating_mul(mult).min(RETRY_MAX_MS)
}

pub fn next_step(state: &RoomChatState, wish: Option<&RoomChatWish>) -> RoomChatStep {
    let Some(wish) = wish else {
        return if state.code.is_some() && state.exit.is_none() {
            RoomChatStep::Clear
        } else {
            RoomChatStep::None
        };
    };
    if state.code.as_deref() == Some(wish.code.as_str()) && state.exit.is_none() {
        return if state.link == RoomChatLink::Idle {
            RoomChatStep::Open {
                code: wish.code.clone(),
            }
        } else {
            RoomChatStep::None
        };
    }
    let same_chat = state.link == RoomChatLink::Open
        && wish.chat_id.is_some()
        && wish.chat_id == state.conversation_id;
    if same_chat && state.exit.is_none() {
        return RoomChatStep::Move {
            code: wish.code.clone(),
        };
    }
    RoomChatStep::Open {
        code: wish.code.clone(),
    }
}

pub fn opening(code: String) -> RoomChatState {
    RoomChatState {
        code: Some(code),
        link: RoomChatLink::Opening,
        ..RoomChatState::default()
    }
}

pub fn opened(state: &RoomChatState, code: &str, conversation_id: ConvId) -> RoomChatState {
    if state.code.as_deref() != Some(code) || state.exit.is_some() {
        return state.clone();
    }
    let mut next = state.clone();
    next.conversation_id = Some(conversation_id);
    next.link = RoomChatLink::Open;
    next.purged = false;
    next.shows_thread = shows_thread(&next);
    next
}

pub fn refused(state: &RoomChatState, code: &str, off: bool) -> RoomChatState {
    if state.code.as_deref() != Some(code) || state.exit.is_some() {
        return state.clone();
    }
    let mut next = state.clone();
    next.link = if off {
        RoomChatLink::Off
    } else {
        RoomChatLink::Failed
    };
    next.shows_thread = shows_thread(&next);
    next
}

pub fn retry(state: &RoomChatState) -> RoomChatState {
    if state.link != RoomChatLink::Failed {
        return state.clone();
    }
    let mut next = state.clone();
    next.link = RoomChatLink::Idle;
    next.shows_thread = shows_thread(&next);
    next
}

pub fn moved(state: &RoomChatState, code: String) -> RoomChatState {
    let mut next = state.clone();
    next.code = Some(code);
    next.shows_thread = shows_thread(&next);
    next
}

pub fn exited(state: &RoomChatState, exit: RoomExit) -> RoomChatState {
    if state.code.is_none() {
        return state.clone();
    }
    let mut next = state.clone();
    next.exit = Some(exit);
    next.shows_thread = shows_thread(&next);
    next
}

pub fn gone(state: &RoomChatState, conversations: &[ConvId]) -> RoomChatState {
    let Some(id) = state.conversation_id else {
        return state.clone();
    };
    if !conversations.contains(&id) {
        return state.clone();
    }
    let mut next = state.clone();
    next.purged = true;
    next.shows_thread = shows_thread(&next);
    next
}

pub fn shows_thread(state: &RoomChatState) -> bool {
    state.link == RoomChatLink::Open && state.exit.is_none() && !state.purged
}
