use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crate::ctx::locked;
use crate::intent::LinkIntent;
use crate::parse::AuthCallback;

pub(crate) const PENDING_TTL_MS: u64 = 15 * 60_000;
const SEEN: usize = 64;

#[derive(Clone, Default)]
pub(crate) struct Inbox(Arc<Mutex<Slots>>);

#[derive(Default)]
struct Slots {
    seen: VecDeque<String>,
    auth: Option<(AuthCallback, u64)>,
    open: Option<(LinkIntent, u64)>,
}

impl Inbox {
    pub(crate) fn fresh(&self, key: &str) -> bool {
        let mut slots = locked(&self.0);
        if slots.seen.iter().any(|seen| seen == key) {
            return false;
        }
        if slots.seen.len() == SEEN {
            slots.seen.pop_front();
        }
        slots.seen.push_back(key.to_owned());
        true
    }

    pub(crate) fn keep_auth(&self, callback: AuthCallback, now: u64) {
        locked(&self.0).auth = Some((callback, now));
    }

    pub(crate) fn take_auth(&self, now: u64) -> Option<AuthCallback> {
        let (callback, at) = locked(&self.0).auth.take()?;
        (now.saturating_sub(at) <= PENDING_TTL_MS).then_some(callback)
    }

    pub(crate) fn keep_open(&self, intent: LinkIntent, now: u64) {
        locked(&self.0).open = Some((intent, now));
    }

    pub(crate) fn take_open(&self, now: u64) -> Option<LinkIntent> {
        let (intent, at) = locked(&self.0).open.take()?;
        (now.saturating_sub(at) <= PENDING_TTL_MS).then_some(intent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn callback(state: &str) -> AuthCallback {
        AuthCallback {
            code: "c".into(),
            state: state.into(),
        }
    }

    #[test]
    fn a_key_passes_once_and_the_ring_forgets_the_oldest() {
        let inbox = Inbox::default();
        assert!(inbox.fresh("a"));
        assert!(!inbox.fresh("a"));
        for n in 0..SEEN {
            assert!(inbox.fresh(&format!("k{n}")));
        }
        assert!(inbox.fresh("a"));
        assert!(!inbox.fresh("k10"));
    }

    #[test]
    fn an_old_state_cannot_come_back_between_two_new_ones() {
        let inbox = Inbox::default();
        assert!(inbox.fresh("a"));
        assert!(inbox.fresh("b"));
        assert!(!inbox.fresh("a"));
    }

    #[test]
    fn pending_is_taken_once_and_keeps_the_last() {
        let inbox = Inbox::default();
        inbox.keep_auth(callback("a"), 0);
        inbox.keep_auth(callback("b"), 0);
        assert_eq!(
            inbox.take_auth(0).map(|found| found.state),
            Some("b".into())
        );
        assert!(inbox.take_auth(0).is_none());
    }

    #[test]
    fn pending_expires_after_fifteen_minutes() {
        let inbox = Inbox::default();
        inbox.keep_auth(callback("a"), 1_000);
        assert!(inbox.take_auth(1_000 + PENDING_TTL_MS + 1).is_none());
        inbox.keep_auth(callback("b"), 1_000);
        assert!(inbox.take_auth(1_000 + PENDING_TTL_MS).is_some());
        let open = LinkIntent::Resolve { url: "u".into() };
        inbox.keep_open(open.clone(), 0);
        assert_eq!(inbox.take_open(PENDING_TTL_MS), Some(open));
        inbox.keep_open(LinkIntent::Resolve { url: "v".into() }, 0);
        assert!(inbox.take_open(PENDING_TTL_MS + 1).is_none());
    }
}
