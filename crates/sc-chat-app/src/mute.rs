use sc_chat::{ConversationSummary, Millis, NotifyLevel};
use tokio::task::JoinHandle;

use crate::chat::Chat;

pub const FOREVER_AFTER_MS: Millis = 365 * 24 * 3_600_000;

pub(crate) struct Lapse {
    pub(crate) at: Millis,
    pub(crate) timer: JoinHandle<()>,
}

pub(crate) struct Muted {
    pub(crate) on: bool,
    pub(crate) until: Option<Millis>,
}

pub(crate) fn muted(summary: &ConversationSummary, now: Millis) -> Muted {
    if summary.notify == NotifyLevel::None {
        return Muted {
            on: true,
            until: None,
        };
    }
    match summary.muted_until {
        Some(until) if until > now => Muted {
            on: true,
            until: (until - now <= FOREVER_AFTER_MS).then_some(until),
        },
        _ => Muted {
            on: false,
            until: None,
        },
    }
}

pub(crate) fn next_lapse<'a>(
    summaries: impl Iterator<Item = &'a ConversationSummary>,
    now: Millis,
) -> Option<Millis> {
    summaries
        .filter(|summary| summary.notify != NotifyLevel::None)
        .filter_map(|summary| muted(summary, now).until)
        .min()
}

impl Chat {
    pub(crate) fn arm_lapse(&self, at: Option<Millis>) {
        let now = self.0.clock.now_ms();
        let mut state = self.state();
        let armed = state.lapse.as_ref().map(|lapse| lapse.at);
        if armed == at && at.is_some_and(|at| at > now) {
            return;
        }
        let mut due = at.is_some_and(|at| at <= now);
        if let Some(old) = state.lapse.take() {
            old.timer.abort();
            due |= old.at <= now;
        }
        if due {
            self.recount();
        }
        let Some(at) = at.filter(|at| *at > now) else {
            return;
        };
        let weak = self.weak();
        let clock = self.0.clock.clone();
        let timer = self.0.handle.spawn(async move {
            clock
                .sleep(u64::try_from(at - clock.now_ms()).unwrap_or(0))
                .await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let chat = Chat(inner);
            if chat.lapsed(at) {
                chat.recount();
            }
        });
        state.lapse = Some(Lapse { at, timer });
    }

    fn lapsed(&self, at: Millis) -> bool {
        let mut state = self.state();
        if state.lapse.as_ref().is_none_or(|lapse| lapse.at != at) {
            return false;
        }
        state.lapse = None;
        true
    }

    fn recount(&self) {
        let weak = self.weak();
        self.0.handle.spawn(async move {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            if let Some(core) = inner.runtime.core() {
                let counted = tokio::task::spawn_blocking(move || core.sync.load_tally()).await;
                if !matches!(counted, Ok(Ok(()))) {
                    tracing::warn!("chat counts were not rebuilt after a mute ended");
                }
            }
            inner.refresh.notify_one();
        });
    }
}

#[cfg(test)]
mod tests {
    use sc_chat::NotifyLevel;
    use sc_chat::testkit::fixtures::summary;
    use uuid::Uuid;

    use super::{FOREVER_AFTER_MS, muted, next_lapse};

    const NOW: i64 = 1_800_000_000_000;

    #[test]
    fn a_far_mute_reads_as_forever_and_a_near_one_keeps_its_end() {
        let mut chat = summary(Uuid::from_u128(1), 1);
        chat.muted_until = Some(NOW + FOREVER_AFTER_MS + 1);
        assert!(muted(&chat, NOW).on);
        assert_eq!(muted(&chat, NOW).until, None);
        chat.muted_until = Some(NOW + 3_600_000);
        assert_eq!(muted(&chat, NOW).until, Some(NOW + 3_600_000));
        assert!(!muted(&chat, NOW + 3_600_000).on);
    }

    #[test]
    fn notify_none_is_muted_with_no_end() {
        let mut chat = summary(Uuid::from_u128(2), 1);
        chat.notify = NotifyLevel::None;
        chat.muted_until = Some(NOW + 1_000);
        assert!(muted(&chat, NOW).on);
        assert_eq!(next_lapse([chat].iter(), NOW), None);
    }

    #[test]
    fn the_next_lapse_is_the_nearest_finite_end() {
        let mut a = summary(Uuid::from_u128(3), 1);
        let mut b = summary(Uuid::from_u128(4), 1);
        a.muted_until = Some(NOW + 9_000);
        b.muted_until = Some(NOW + 4_000);
        assert_eq!(next_lapse([a, b].iter(), NOW), Some(NOW + 4_000));
    }
}
