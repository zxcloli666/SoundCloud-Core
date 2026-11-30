use std::time::Duration;

use tokio::time::Instant;

use crate::cache::Cache;
use crate::meta::PlaybackQuality;
use crate::sync::lock;

pub(crate) const REFUSAL_TTL: Duration = Duration::from_secs(600);

pub(crate) struct Refusal {
    session: Option<String>,
    tier: PlaybackQuality,
    until: Instant,
}

impl Refusal {
    fn holds(&self, session: Option<&str>) -> bool {
        self.session.as_deref() == session && Instant::now() < self.until
    }
}

fn below(tier: PlaybackQuality) -> PlaybackQuality {
    match tier {
        PlaybackQuality::Uq => PlaybackQuality::Hq,
        _ => PlaybackQuality::Sq,
    }
}

fn capped(
    wanted: PlaybackQuality,
    refusal: Option<&Refusal>,
    session: Option<&str>,
) -> PlaybackQuality {
    match refusal {
        Some(held) if held.holds(session) && wanted.rank() >= held.tier.rank() => below(held.tier),
        _ => wanted,
    }
}

impl Cache {
    pub(crate) fn allowed_quality(
        &self,
        wanted: PlaybackQuality,
        session: Option<&str>,
    ) -> PlaybackQuality {
        capped(wanted, lock(&self.refusal).as_ref(), session)
    }

    pub(crate) fn refuses(&self, tier: PlaybackQuality, session: Option<&str>) -> bool {
        self.allowed_quality(tier, session).rank() < tier.rank()
    }

    pub(crate) fn note_refused(
        &self,
        tier: PlaybackQuality,
        session: Option<&str>,
        hold: Duration,
    ) {
        if tier.rank() == PlaybackQuality::Sq.rank() || hold.is_zero() {
            return;
        }
        let hold = hold.min(REFUSAL_TTL);
        let mut refusal = lock(&self.refusal);
        if refusal
            .as_ref()
            .is_some_and(|held| held.holds(session) && held.tier.rank() <= tier.rank())
        {
            return;
        }
        *refusal = Some(Refusal {
            session: session.map(str::to_string),
            tier,
            until: Instant::now() + hold,
        });
        drop(refusal);
        tracing::warn!(
            "[TrackCache] server refused {} for this session, asking at most {} for {} s",
            tier.label(),
            below(tier).label(),
            hold.as_secs()
        );
    }

    pub fn forget_refusal(&self) {
        *lock(&self.refusal) = None;
    }
}

#[cfg(test)]
mod tests {
    use PlaybackQuality::{Hq, Sq, Uq};

    use super::*;
    use crate::testing::fixture;

    fn refused(tier: PlaybackQuality, session: &str, ttl: Duration) -> Refusal {
        Refusal {
            session: Some(session.to_string()),
            tier,
            until: Instant::now() + ttl,
        }
    }

    #[test]
    fn a_refused_tier_drops_the_ask_one_step_below_it() {
        let hq = refused(Hq, "s1", REFUSAL_TTL);
        assert_eq!(capped(Hq, Some(&hq), Some("s1")).label(), "sq");
        assert_eq!(capped(Uq, Some(&hq), Some("s1")).label(), "sq");
        assert_eq!(capped(Sq, Some(&hq), Some("s1")).label(), "sq");

        let uq = refused(Uq, "s1", REFUSAL_TTL);
        assert_eq!(capped(Uq, Some(&uq), Some("s1")).label(), "hq");
        assert_eq!(capped(Hq, Some(&uq), Some("s1")).label(), "hq");
    }

    #[tokio::test]
    async fn a_refusal_ends_with_its_session_or_its_time() {
        let hq = refused(Hq, "s1", REFUSAL_TTL);
        assert_eq!(capped(Hq, Some(&hq), Some("s2")).label(), "hq");
        assert_eq!(capped(Hq, Some(&hq), None).label(), "hq");
        assert_eq!(capped(Hq, None, Some("s1")).label(), "hq");

        let gone = refused(Hq, "s1", Duration::ZERO);
        assert_eq!(capped(Hq, Some(&gone), Some("s1")).label(), "hq");
    }

    #[tokio::test]
    async fn the_lowest_refusal_wins_and_sq_is_never_refused() {
        let rig = fixture("refusal");
        let cache = &rig.cache;
        cache.note_refused(Sq, Some("s1"), REFUSAL_TTL);
        assert_eq!(cache.allowed_quality(Hq, Some("s1")).label(), "hq");

        cache.note_refused(Hq, Some("s1"), REFUSAL_TTL);
        cache.note_refused(Uq, Some("s1"), REFUSAL_TTL);
        assert_eq!(cache.allowed_quality(Uq, Some("s1")).label(), "sq");
        assert_eq!(cache.allowed_quality(Hq, Some("s2")).label(), "hq");
    }

    #[tokio::test]
    async fn a_refusal_holds_as_long_as_the_server_asked_but_never_past_the_cap() {
        let rig = fixture("refusal-hold");
        let cache = &rig.cache;
        cache.note_refused(Hq, Some("s1"), Duration::ZERO);
        assert_eq!(cache.allowed_quality(Hq, Some("s1")).label(), "hq");

        cache.note_refused(Hq, Some("s1"), Duration::from_secs(86_400));
        let until = lock(&cache.refusal).as_ref().map(|held| held.until);
        assert!(until.is_some_and(|until| until <= Instant::now() + REFUSAL_TTL));
    }

    #[tokio::test]
    async fn a_premium_change_forgets_the_refusal() {
        let rig = fixture("refusal-premium");
        let cache = &rig.cache;
        cache.note_refused(Hq, Some("s1"), REFUSAL_TTL);
        assert_eq!(cache.allowed_quality(Uq, Some("s1")).label(), "sq");
        cache.forget_refusal();
        assert_eq!(cache.allowed_quality(Uq, Some("s1")).label(), "uq");
    }
}
