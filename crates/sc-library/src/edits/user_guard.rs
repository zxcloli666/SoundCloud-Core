use std::time::{Duration, Instant};

use sc_model::UserProfile;

use crate::library::Library;

const USER_GUARD: Duration = Duration::from_secs(30);

#[derive(Clone, Debug)]
struct Guarded<T> {
    value: T,
    confirmed_at: Instant,
    until: Instant,
}

impl<T> Guarded<T> {
    fn new(value: T) -> Self {
        let now = Instant::now();
        Self {
            value,
            confirmed_at: now,
            until: now + USER_GUARD,
        }
    }

    fn active(&self, now: Instant, started_at: Instant) -> bool {
        now < self.until || started_at < self.confirmed_at
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct UserGuard {
    followers_count: Option<Guarded<u32>>,
    followings_count: Option<Guarded<u32>>,
}

impl UserGuard {
    fn is_empty(&self) -> bool {
        self.followers_count.is_none() && self.followings_count.is_none()
    }
}

impl Library {
    pub(crate) fn guard_user_followers(&self, urn: &str, count: u32) {
        let mut edits = self.edits();
        let entry = edits.user_guards.entry(urn.to_string()).or_default();
        entry.followers_count = Some(Guarded::new(count));
    }

    pub(crate) fn guard_user_followings(&self, urn: &str, count: u32) {
        let mut edits = self.edits();
        let entry = edits.user_guards.entry(urn.to_string()).or_default();
        entry.followings_count = Some(Guarded::new(count));
    }

    pub(crate) fn drop_user_followers_guard(&self, urn: &str) {
        let mut edits = self.edits();
        if let Some(guard) = edits.user_guards.get_mut(urn) {
            guard.followers_count = None;
            if guard.is_empty() {
                edits.user_guards.remove(urn);
            }
        }
    }

    pub(crate) fn drop_user_followings_guard(&self, urn: &str) {
        let mut edits = self.edits();
        if let Some(guard) = edits.user_guards.get_mut(urn) {
            guard.followings_count = None;
            if guard.is_empty() {
                edits.user_guards.remove(urn);
            }
        }
    }

    pub(crate) fn put_user(&self, fresh: &UserProfile, started_at: Instant) {
        let mut next = match self.0.entities.user(&fresh.user.urn) {
            Some(known) => crate::merge::merged(&known, fresh),
            None => fresh.clone(),
        };
        self.apply_user_entity_guard(&fresh.user.urn, started_at, &mut next);
        self.0.entities.set_user_if_changed(&fresh.user.urn, next);
    }

    fn apply_user_entity_guard(&self, urn: &str, started_at: Instant, user: &mut UserProfile) {
        let now = Instant::now();
        let mut edits = self.edits();
        let Some(guard) = edits.user_guards.get_mut(urn) else {
            return;
        };
        if let Some(expected) = &guard.followers_count {
            if !expected.active(now, started_at) {
                guard.followers_count = None;
            } else {
                user.user.followers_count = Some(expected.value);
            }
        }
        if let Some(expected) = &guard.followings_count {
            if !expected.active(now, started_at) {
                guard.followings_count = None;
            } else {
                user.user.followings_count = Some(expected.value);
            }
        }
        if guard.is_empty() {
            edits.user_guards.remove(urn);
        }
    }
}
