use sc_chat::{ChatPhase, ChatStatus};
use sc_notify::BadgeState;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatBadge {
    pub count: u32,
    pub mention: bool,
    pub label: Option<String>,
    pub unread: u32,
    pub requests: u32,
}

pub(crate) fn state_of(status: &ChatStatus) -> BadgeState {
    if !counts(status.phase) {
        return BadgeState::EMPTY;
    }
    BadgeState {
        count: status
            .unread
            .max(status.mentions)
            .saturating_add(status.requests),
        mention: status.mentions > 0,
    }
}

impl ChatBadge {
    pub(crate) fn of(status: &ChatStatus) -> Self {
        let state = state_of(status);
        let counted = counts(status.phase);
        Self {
            count: state.count,
            mention: state.mention,
            label: state.label(),
            unread: if counted { status.unread } else { 0 },
            requests: if counted { status.requests } else { 0 },
        }
    }
}

fn counts(phase: ChatPhase) -> bool {
    matches!(phase, ChatPhase::Ready | ChatPhase::Starting)
}

#[cfg(test)]
mod tests {
    use sc_chat::{ChatPhase, ChatStatus};
    use sc_notify::BadgeState;

    use super::{ChatBadge, state_of};

    fn status(phase: ChatPhase, unread: u32, mentions: u32, requests: u32) -> ChatStatus {
        ChatStatus {
            phase,
            unread,
            mentions,
            requests,
            ..ChatStatus::off()
        }
    }

    #[test]
    fn only_a_live_chat_counts() {
        assert_eq!(
            state_of(&status(ChatPhase::Revoked, 4, 1, 1)),
            BadgeState::EMPTY
        );
        assert_eq!(
            state_of(&status(ChatPhase::SignedOut, 4, 0, 0)),
            BadgeState::EMPTY
        );
        assert_eq!(
            ChatBadge::of(&status(ChatPhase::Off, 4, 1, 2)),
            ChatBadge::default()
        );
    }

    #[test]
    fn the_count_is_the_larger_of_unread_and_mentions_plus_requests() {
        let badge = ChatBadge::of(&status(ChatPhase::Ready, 3, 5, 2));
        assert_eq!(badge.count, 7);
        assert!(badge.mention);
        assert_eq!(badge.label.as_deref(), Some("@7"));
        assert_eq!((badge.unread, badge.requests), (3, 2));
        let quiet = ChatBadge::of(&status(ChatPhase::Starting, 120, 0, 0));
        assert_eq!(quiet.label.as_deref(), Some("99+"));
        assert!(!quiet.mention);
    }
}
