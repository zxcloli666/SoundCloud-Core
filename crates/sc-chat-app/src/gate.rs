use sc_chat::ChatPhase;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatGate {
    Keychain,
    Relogin,
    Revoked,
    Off,
    Limit,
    Loading,
    Open,
}

pub(crate) fn gate_of(enabled: bool, phase: ChatPhase, limited: bool, signed_in: bool) -> ChatGate {
    match phase {
        ChatPhase::KeychainDenied | ChatPhase::KeychainUnavailable => ChatGate::Keychain,
        ChatPhase::Unbound | ChatPhase::BoundOther => ChatGate::Relogin,
        ChatPhase::SignedOut if signed_in => ChatGate::Relogin,
        ChatPhase::Revoked => ChatGate::Revoked,
        _ if !enabled => ChatGate::Off,
        ChatPhase::Starting if limited => ChatGate::Limit,
        ChatPhase::Ready => ChatGate::Open,
        _ => ChatGate::Loading,
    }
}

pub(crate) fn shown(enabled: bool, known: bool, phase: ChatPhase, signed_in: bool) -> bool {
    if enabled || known {
        return enabled;
    }
    matches!(
        gate_of(false, phase, false, signed_in),
        ChatGate::Keychain | ChatGate::Relogin | ChatGate::Revoked
    )
}

#[cfg(test)]
mod tests {
    use sc_chat::ChatPhase;

    use super::{ChatGate, gate_of, shown};

    #[test]
    fn account_problems_win_over_everything() {
        assert_eq!(
            gate_of(true, ChatPhase::KeychainDenied, true, true),
            ChatGate::Keychain
        );
        assert_eq!(
            gate_of(false, ChatPhase::KeychainUnavailable, false, true),
            ChatGate::Keychain
        );
        assert_eq!(
            gate_of(false, ChatPhase::BoundOther, false, true),
            ChatGate::Relogin
        );
        assert_eq!(
            gate_of(false, ChatPhase::Unbound, false, false),
            ChatGate::Relogin
        );
        assert_eq!(
            gate_of(false, ChatPhase::Revoked, false, true),
            ChatGate::Revoked
        );
    }

    #[test]
    fn a_chat_sign_out_asks_for_a_relogin_only_inside_a_signed_in_app() {
        assert_eq!(
            gate_of(true, ChatPhase::SignedOut, false, true),
            ChatGate::Relogin
        );
        assert_eq!(
            gate_of(true, ChatPhase::SignedOut, false, false),
            ChatGate::Loading
        );
        assert_eq!(
            gate_of(false, ChatPhase::SignedOut, false, false),
            ChatGate::Off
        );
    }

    #[test]
    fn the_rest_follows_the_switch_the_limit_and_the_phase() {
        assert_eq!(gate_of(false, ChatPhase::Ready, false, true), ChatGate::Off);
        assert_eq!(
            gate_of(true, ChatPhase::Starting, true, true),
            ChatGate::Limit
        );
        assert_eq!(
            gate_of(true, ChatPhase::Starting, false, true),
            ChatGate::Loading
        );
        assert_eq!(gate_of(true, ChatPhase::Ready, true, true), ChatGate::Open);
    }

    #[test]
    fn the_nav_entry_waits_for_the_config_unless_the_account_needs_the_user() {
        assert!(shown(true, true, ChatPhase::Ready, true));
        assert!(!shown(false, true, ChatPhase::Ready, true));
        assert!(!shown(false, false, ChatPhase::Starting, true));
        assert!(shown(false, false, ChatPhase::KeychainDenied, true));
        assert!(shown(false, false, ChatPhase::SignedOut, true));
    }
}
