use sc_chat::{ChatError, ChatPhase};

use crate::Inner;
use crate::retry;

const QUIET_KEYCHAIN_FAILURES: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Halt {
    Restart,
    Phase(ChatPhase),
    Retry(u64),
    Wait(ChatPhase, u64),
}

impl Inner {
    pub(crate) fn halt(&self, error: &ChatError, failures: u32) -> Halt {
        if let Some(phase) = parked_phase(error) {
            return Halt::Phase(phase);
        }
        match error {
            ChatError::Keychain => keychain_unavailable(failures),
            ChatError::Busy { retry_ms } => Halt::Retry(retry::busy(*retry_ms)),
            ChatError::Clock { server_now } => {
                self.api.channel().note_server_now(*server_now);
                Halt::Retry(retry::clock(failures))
            }
            _ => Halt::Retry(retry::backoff(failures)),
        }
    }

    pub(crate) fn fail(&self, error: &ChatError, failures: &mut u32) -> Halt {
        *failures += 1;
        self.halt(error, *failures)
    }
}

pub(crate) fn parked_phase(error: &ChatError) -> Option<ChatPhase> {
    match error {
        ChatError::ReloginRequired => Some(ChatPhase::Unbound),
        ChatError::SessionBoundOther => Some(ChatPhase::BoundOther),
        ChatError::DeviceRevoked => Some(ChatPhase::Revoked),
        ChatError::Disabled => Some(ChatPhase::Off),
        ChatError::KeychainDenied => Some(ChatPhase::KeychainDenied),
        _ => None,
    }
}

pub(crate) fn keychain_unavailable(failures: u32) -> Halt {
    let pause = retry::backoff(failures);
    if failures > QUIET_KEYCHAIN_FAILURES {
        Halt::Wait(ChatPhase::KeychainUnavailable, pause)
    } else {
        Halt::Retry(pause)
    }
}

#[cfg(test)]
mod tests {
    use sc_chat::{ChatError, ChatPhase};

    use super::{Halt, keychain_unavailable, parked_phase};

    #[test]
    fn a_refused_keychain_parks_the_chat_until_the_user_retries() {
        assert_eq!(
            parked_phase(&ChatError::KeychainDenied),
            Some(ChatPhase::KeychainDenied)
        );
        assert_eq!(parked_phase(&ChatError::Keychain), None);
        assert_eq!(parked_phase(&ChatError::Offline), None);
    }

    #[test]
    fn server_answers_that_need_the_user_park_the_chat() {
        assert_eq!(
            parked_phase(&ChatError::ReloginRequired),
            Some(ChatPhase::Unbound)
        );
        assert_eq!(
            parked_phase(&ChatError::SessionBoundOther),
            Some(ChatPhase::BoundOther)
        );
        assert_eq!(
            parked_phase(&ChatError::DeviceRevoked),
            Some(ChatPhase::Revoked)
        );
        assert_eq!(parked_phase(&ChatError::Disabled), Some(ChatPhase::Off));
    }

    #[test]
    fn a_keychain_that_keeps_failing_parks_the_chat_visibly_and_keeps_retrying() {
        assert!(matches!(keychain_unavailable(1), Halt::Retry(_)));
        for failures in [2, 5, 6, 50] {
            assert!(matches!(
                keychain_unavailable(failures),
                Halt::Wait(ChatPhase::KeychainUnavailable, pause) if pause > 0
            ));
        }
    }
}
