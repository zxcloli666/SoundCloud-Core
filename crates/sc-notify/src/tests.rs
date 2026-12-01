use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::{
    Alert, BODY_MAX_CHARS, Badge, BadgeState, ClickHandler, Clock, History, NoopBadge,
    NoopNotifier, Notifier, ONE_PER_KEY_MS, OPEN_WITHIN_MS, SoundKind, SystemClock, cut_body,
    one_line,
};

struct FakeClock(AtomicI64);

impl FakeClock {
    fn at(ms: i64) -> Arc<Self> {
        Arc::new(Self(AtomicI64::new(ms)))
    }

    fn set(&self, ms: i64) {
        self.0.store(ms, Ordering::Release);
    }
}

impl Clock for FakeClock {
    fn now_ms(&self) -> i64 {
        self.0.load(Ordering::Acquire)
    }
}

#[derive(Default)]
struct RecordingNotifier {
    shown: Mutex<Vec<Alert>>,
    handlers: Mutex<Vec<ClickHandler>>,
}

impl Notifier for RecordingNotifier {
    fn show(&self, alert: Alert) {
        self.shown.lock().unwrap().push(alert);
    }

    fn on_click(&self, handler: ClickHandler) {
        self.handlers.lock().unwrap().push(handler);
    }

    fn clicked(&self, id: &str) {
        let handlers = self.handlers.lock().unwrap().clone();
        for handler in handlers {
            handler(id);
        }
    }
}

#[test]
fn one_notification_per_key_every_five_seconds() {
    let clock = FakeClock::at(1_000);
    let mut history = History::with_clock(clock.clone());
    history.shown("conv-1");

    clock.set(1_000 + ONE_PER_KEY_MS - 1);
    assert!(history.recently_shown("conv-1"));
    assert!(history.is_throttled("conv-1"));
    assert!(!history.recently_shown("conv-2"));
    assert!(!history.is_throttled("conv-2"));

    clock.set(1_000 + ONE_PER_KEY_MS);
    assert!(!history.recently_shown("conv-1"));
    assert!(!history.is_throttled("conv-1"));
}

#[test]
fn no_alert_for_a_key_opened_within_ten_seconds() {
    let clock = FakeClock::at(1_000);
    let mut history = History::with_clock(clock.clone());
    history.opened("conv-1");

    clock.set(1_000 + OPEN_WITHIN_MS - 1);
    assert!(history.recently_opened("conv-1"));
    assert!(history.is_throttled("conv-1"));
    assert!(!history.recently_opened("conv-2"));
    assert!(!history.is_throttled("conv-2"));

    clock.set(1_000 + OPEN_WITHIN_MS);
    assert!(!history.recently_opened("conv-1"));
    assert!(!history.is_throttled("conv-1"));
}

#[test]
fn opening_a_key_clears_its_pending_open_only() {
    let clock = FakeClock::at(1_000);
    let mut history = History::with_clock(clock.clone());
    history.shown("conv-1");
    clock.set(2_000);
    history.opened("conv-2");
    assert_eq!(history.take_open().as_deref(), Some("conv-1"));

    history.shown("conv-1");
    clock.set(3_000);
    history.opened("conv-1");
    assert_eq!(history.take_open(), None);
}

#[test]
fn focus_soon_after_a_notification_opens_that_key_once() {
    let clock = FakeClock::at(1_000);
    let mut history = History::with_clock(clock.clone());
    history.shown("first");
    clock.set(2_000);
    history.shown("last");

    clock.set(2_000 + OPEN_WITHIN_MS);
    assert_eq!(history.take_open().as_deref(), Some("last"));
    assert_eq!(history.take_open(), None);
}

#[test]
fn late_focus_or_a_forgotten_open_opens_nothing() {
    let clock = FakeClock::at(1_000);
    let mut history = History::with_clock(clock.clone());
    history.shown("conv-1");

    clock.set(1_000 + OPEN_WITHIN_MS + 1);
    assert_eq!(history.take_open(), None);

    clock.set(5_000);
    history.shown("conv-1");
    history.forget_open();
    clock.set(5_001);
    assert_eq!(history.take_open(), None);
}

#[test]
fn first_alert_fires_once_per_key() {
    let mut history = History::with_clock(FakeClock::at(1_000));
    assert!(history.first_alert("device-9"));
    assert!(!history.first_alert("device-9"));
    assert!(history.first_alert("device-10"));
}

#[test]
fn clear_resets_history_and_keeps_clock() {
    let clock = FakeClock::at(1_000);
    let mut history = History::with_clock(clock.clone());
    history.shown("conv-1");
    history.opened("conv-2");
    assert!(history.first_alert("device-1"));

    history.clear();
    assert!(!history.is_throttled("conv-1"));
    assert!(!history.is_throttled("conv-2"));
    assert_eq!(history.take_open(), None);
    assert!(history.first_alert("device-1"));

    history.shown("conv-3");
    clock.set(1_000 + ONE_PER_KEY_MS - 1);
    assert!(history.recently_shown("conv-3"));
}

#[test]
fn backwards_clock_jump_does_not_stick_throttle() {
    let clock = FakeClock::at(10_000);
    let mut history = History::with_clock(clock.clone());
    history.shown("conv-1");
    history.opened("conv-2");

    clock.set(5_000);
    assert!(!history.recently_shown("conv-1"));
    assert!(!history.recently_opened("conv-2"));
    assert_eq!(history.take_open(), None);
}

#[test]
fn system_clock_reports_positive_epoch_millis() {
    assert!(SystemClock.now_ms() > 0);
    let history = History::default();
    assert!(!history.is_throttled("conv-1"));
}

#[test]
fn empty_badge_has_no_label_glyph_or_title_prefix() {
    let empty = BadgeState::from_counts(0, 0);
    assert_eq!(empty, BadgeState::EMPTY);
    assert!(!empty.has_unread());
    assert_eq!(empty.label(), None);
    assert_eq!(empty.glyph(), None);
    assert_eq!(empty.title("SoundCloud Desktop"), "SoundCloud Desktop");

    let zero_with_flag = BadgeState {
        count: 0,
        mention: true,
    };
    assert_eq!(zero_with_flag.label(), None);
    assert_eq!(zero_with_flag.glyph(), None);
}

#[test]
fn badge_counts_unread_and_caps_label_and_glyph() {
    let three = BadgeState::from_counts(3, 0);
    assert!(three.has_unread());
    assert_eq!(three.label().as_deref(), Some("3"));
    assert_eq!(three.glyph().as_deref(), Some("3"));

    assert_eq!(BadgeState::from_counts(9, 0).glyph().as_deref(), Some("9"));
    assert_eq!(
        BadgeState::from_counts(10, 0).glyph().as_deref(),
        Some("9+")
    );
    assert_eq!(
        BadgeState::from_counts(99, 0).label().as_deref(),
        Some("99")
    );
    assert_eq!(
        BadgeState::from_counts(100, 0).label().as_deref(),
        Some("99+")
    );
    assert_eq!(
        BadgeState::from_counts(150, 0).label().as_deref(),
        Some("99+")
    );
    assert_eq!(
        BadgeState::from_counts(12, 0).glyph().as_deref(),
        Some("9+")
    );
}

#[test]
fn a_mention_prefixes_at_and_uses_max_of_unread_and_mentions() {
    let both = BadgeState::from_counts(3, 1);
    assert_eq!(both.count, 3);
    assert!(both.mention);
    assert_eq!(both.label().as_deref(), Some("@3"));
    assert_eq!(both.glyph().as_deref(), Some("@"));

    let mentions_only = BadgeState::from_counts(0, 2);
    assert_eq!(mentions_only.count, 2);
    assert!(mentions_only.mention);
    assert_eq!(mentions_only.label().as_deref(), Some("@2"));
    assert_eq!(mentions_only.glyph().as_deref(), Some("@"));

    let many_mentions = BadgeState::from_counts(2, 120);
    assert_eq!(many_mentions.count, 120);
    assert_eq!(many_mentions.label().as_deref(), Some("@99+"));
    assert_eq!(many_mentions.glyph().as_deref(), Some("@"));
}

#[test]
fn title_gets_a_prefix_only_with_unread() {
    assert_eq!(
        BadgeState::from_counts(0, 0).title("SoundCloud Desktop"),
        "SoundCloud Desktop"
    );
    assert_eq!(
        BadgeState::from_counts(4, 0).title("SoundCloud Desktop"),
        "(4) SoundCloud Desktop"
    );
    assert_eq!(
        BadgeState::from_counts(4, 2).title("SoundCloud Desktop"),
        "(@4) SoundCloud Desktop"
    );
}

#[test]
fn short_and_exact_limit_bodies_are_unchanged() {
    assert_eq!(cut_body(""), "");
    assert_eq!(cut_body("hello"), "hello");
    let exact_ascii = "a".repeat(BODY_MAX_CHARS);
    assert_eq!(cut_body(&exact_ascii), exact_ascii);
    let exact_emoji = "🎵".repeat(BODY_MAX_CHARS);
    assert_eq!(cut_body(&exact_emoji), exact_emoji);
}

#[test]
fn long_body_cuts_at_180_chars_with_ellipsis_and_trims_trailing_space() {
    let long = "a".repeat(500);
    let cut = cut_body(&long);
    assert_eq!(cut.chars().count(), BODY_MAX_CHARS);
    assert!(cut.ends_with('…'));

    let with_space = format!("{}   trailing words", "a".repeat(BODY_MAX_CHARS - 2));
    let trimmed = cut_body(&with_space);
    assert_eq!(trimmed, format!("{}…", "a".repeat(BODY_MAX_CHARS - 2)));
}

#[test]
fn long_multibyte_bodies_cut_on_char_boundaries() {
    for ch in ['я', '한', '🎵'] {
        let input = ch.to_string().repeat(BODY_MAX_CHARS + 20);
        let cut = cut_body(&input);
        assert_eq!(cut.chars().count(), BODY_MAX_CHARS);
        assert!(cut.ends_with('…'));
        assert!(
            cut.chars()
                .take(BODY_MAX_CHARS - 1)
                .all(|found| found == ch)
        );
    }

    let mixed = "привет 🎧 안녕 ".repeat(30);
    let cut = cut_body(&mixed);
    assert!(cut.chars().count() <= BODY_MAX_CHARS);
    assert!(cut.ends_with('…'));
    assert!(!cut.trim_end_matches('…').ends_with(' '));
}

#[test]
fn one_line_collapses_whitespace_and_strips_control_chars() {
    assert_eq!(one_line("see you at  8\n tonight"), "see you at 8 tonight");
    assert_eq!(one_line("a\u{0}b\u{7}c\u{1b}[31md"), "a b c [31md");
    assert_eq!(one_line("  \t\r\n  "), "");
}

#[test]
fn noop_ports_are_object_safe_and_do_nothing() {
    let notifier: Arc<dyn Notifier> = Arc::new(NoopNotifier);
    let clicks = Arc::new(AtomicUsize::new(0));
    let counter = clicks.clone();
    notifier.on_click(Arc::new(move |_| {
        counter.fetch_add(1, Ordering::Relaxed);
    }));
    notifier.show(Alert {
        id: "alert-1".to_owned(),
        title: Some("Title".to_owned()),
        body: cut_body("body"),
        sound: SoundKind::Message,
        group: Some("group-1".to_owned()),
    });
    notifier.clicked("alert-1");
    assert_eq!(clicks.load(Ordering::Relaxed), 0);

    let badge: Arc<dyn Badge> = Arc::new(NoopBadge);
    badge.set(BadgeState::from_counts(5, 1));
    badge.set(BadgeState::EMPTY);
}

#[test]
fn notifier_port_reports_clicks_back_by_alert_id() {
    let recorder = Arc::new(RecordingNotifier::default());
    let port: Arc<dyn Notifier> = recorder.clone();
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = seen.clone();
    port.on_click(Arc::new(move |id| {
        sink.lock().unwrap().push(id.to_owned());
    }));

    let alert = Alert {
        id: "chat:42".to_owned(),
        title: None,
        body: cut_body("new message"),
        sound: SoundKind::Silent,
        group: Some("42".to_owned()),
    };
    port.show(alert.clone());
    port.clicked("chat:42");

    assert_eq!(recorder.shown.lock().unwrap().as_slice(), &[alert]);
    assert_eq!(seen.lock().unwrap().as_slice(), &["chat:42".to_owned()]);
}
