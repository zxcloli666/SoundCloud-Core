use crate::played::{Playback, PlayedTrack};
use crate::status::LivePhase;
use crate::stored::Scrobble;
use crate::tracker::{Action, Tracker};

const START_MS: u64 = 1_700_000_000_000;

fn track(urn: &str, duration: f64) -> PlayedTrack {
    PlayedTrack {
        urn: urn.into(),
        artist: "Artist".into(),
        title: "Song".into(),
        duration_secs: duration,
        url: Some("https://soundcloud.com/a/song?in=playlist".into()),
    }
}

fn playing(position: f64) -> Playback {
    Playback {
        position,
        playing: true,
        duration: 0.0,
    }
}

fn paused(position: f64) -> Playback {
    Playback {
        playing: false,
        ..playing(position)
    }
}

struct Run {
    tracker: Tracker,
    at_ms: u64,
    actions: Vec<Action>,
}

impl Run {
    fn new() -> Self {
        let mut tracker = Tracker::default();
        tracker.set_account(true);
        Self {
            tracker,
            at_ms: START_MS,
            actions: Vec::new(),
        }
    }

    fn start(&mut self, track: PlayedTrack, playback: Playback) {
        self.actions
            .extend(self.tracker.started(track, playback, self.at_ms));
    }

    fn tick(&mut self, playback: Playback) {
        self.at_ms += 1000;
        self.actions
            .extend(self.tracker.advance(playback, self.at_ms));
    }

    fn listen(&mut self, from: f64, seconds: u32) {
        for step in 1..=seconds {
            self.tick(playing(from + f64::from(step)));
        }
    }

    fn submits(&self) -> Vec<&Scrobble> {
        self.actions
            .iter()
            .filter_map(|action| match action {
                Action::Submit(track) => Some(track),
                Action::NowPlaying(_) => None,
            })
            .collect()
    }

    fn now_playings(&self) -> usize {
        self.actions
            .iter()
            .filter(|action| matches!(action, Action::NowPlaying(_)))
            .count()
    }
}

#[test]
fn a_track_of_thirty_seconds_or_less_never_counts() {
    let mut run = Run::new();
    run.start(track("a", 30.0), playing(0.0));
    run.listen(0.0, 30);
    assert!(run.actions.is_empty());
    assert_eq!(run.tracker.live().phase, LivePhase::Short);
}

#[test]
fn a_track_just_over_thirty_seconds_counts_after_half() {
    let mut run = Run::new();
    run.start(track("a", 31.0), playing(0.0));
    run.listen(0.0, 15);
    assert!(run.submits().is_empty());
    run.listen(15.0, 1);
    assert_eq!(run.submits().len(), 1);
}

#[test]
fn half_of_the_track_is_the_threshold() {
    let mut run = Run::new();
    run.start(track("a", 100.0), playing(0.0));
    run.listen(0.0, 49);
    assert!(run.submits().is_empty());
    assert_eq!(run.tracker.live().phase, LivePhase::Listening);
    run.listen(49.0, 1);
    let submits = run.submits();
    assert_eq!(submits.len(), 1);
    assert_eq!(submits[0].artist, "Artist");
    assert_eq!(submits[0].duration_secs, Some(100));
    assert_eq!(
        submits[0].url.as_deref(),
        Some("https://soundcloud.com/a/song")
    );
    assert_eq!(submits[0].timestamp, (START_MS / 1000) as i64);
    assert_eq!(run.tracker.live().phase, LivePhase::Scrobbled);
}

#[test]
fn a_long_track_counts_after_four_minutes() {
    let mut run = Run::new();
    run.start(track("a", 900.0), playing(0.0));
    run.listen(0.0, 239);
    assert!(run.submits().is_empty());
    run.listen(239.0, 1);
    assert_eq!(run.submits().len(), 1);
    assert_eq!(run.tracker.live().threshold, 240);
}

#[test]
fn pause_time_does_not_count() {
    let mut run = Run::new();
    run.start(track("a", 100.0), playing(0.0));
    run.listen(0.0, 20);
    for _ in 0..600 {
        run.tick(paused(20.0));
    }
    run.listen(20.0, 29);
    assert!(run.submits().is_empty());
    assert_eq!(run.tracker.live().played, 49);
    run.listen(49.0, 1);
    assert_eq!(run.submits().len(), 1);
}

#[test]
fn a_seek_forward_skips_the_part_not_heard() {
    let mut run = Run::new();
    run.start(track("a", 100.0), playing(0.0));
    run.listen(0.0, 10);
    run.tick(playing(95.0));
    run.listen(95.0, 3);
    assert!(run.submits().is_empty());
    assert_eq!(run.tracker.live().played, 13);
}

#[test]
fn a_seek_back_does_not_take_time_away_or_add_it() {
    let mut run = Run::new();
    run.start(track("a", 100.0), playing(0.0));
    run.listen(0.0, 30);
    run.tick(playing(5.0));
    assert_eq!(run.tracker.live().played, 30);
    run.listen(5.0, 20);
    assert_eq!(run.submits().len(), 1);
}

#[test]
fn a_counted_play_is_sent_once() {
    let mut run = Run::new();
    run.start(track("a", 100.0), playing(0.0));
    run.listen(0.0, 100);
    assert_eq!(run.submits().len(), 1);
}

#[test]
fn a_repeat_after_a_counted_play_counts_again() {
    let mut run = Run::new();
    run.start(track("a", 100.0), playing(0.0));
    run.listen(0.0, 100);
    assert_eq!(run.submits().len(), 1);
    run.tick(playing(0.5));
    assert_eq!(run.tracker.live().phase, LivePhase::Listening);
    assert_eq!(run.tracker.live().played, 0);
    run.listen(0.5, 50);
    let submits = run.submits();
    assert_eq!(submits.len(), 2);
    assert!(submits[1].timestamp > submits[0].timestamp);
    assert_eq!(run.tracker.live().sent, 2);
}

#[test]
fn a_restart_before_the_play_counted_keeps_the_same_session() {
    let mut run = Run::new();
    run.start(track("a", 100.0), playing(0.0));
    run.listen(0.0, 30);
    run.tick(playing(0.5));
    run.listen(0.5, 20);
    assert_eq!(run.submits().len(), 1);
}

#[test]
fn skipping_early_counts_nothing() {
    let mut run = Run::new();
    run.start(track("a", 100.0), playing(0.0));
    run.listen(0.0, 20);
    run.start(track("b", 100.0), playing(0.0));
    assert_eq!(run.tracker.live().urn.as_deref(), Some("b"));
    assert_eq!(run.tracker.live().played, 0);
    run.listen(0.0, 49);
    assert!(run.submits().is_empty());
    run.listen(49.0, 1);
    assert_eq!(run.submits().len(), 1);
}

#[test]
fn the_same_track_started_again_is_a_new_session() {
    let mut run = Run::new();
    run.start(track("a", 100.0), playing(0.0));
    run.listen(0.0, 40);
    run.start(track("a", 100.0), playing(0.0));
    run.listen(0.0, 49);
    assert!(run.submits().is_empty());
}

#[test]
fn ending_the_queue_clears_the_live_state() {
    let mut run = Run::new();
    run.start(track("a", 100.0), playing(0.0));
    run.listen(0.0, 60);
    run.tracker.ended();
    assert_eq!(run.tracker.live().phase, LivePhase::Idle);
    assert_eq!(run.tracker.live().urn, None);
    assert_eq!(run.tracker.live().sent, 1);
    assert!(run.tracker.advance(playing(61.0), run.at_ms).is_empty());
}

#[test]
fn the_engine_duration_is_used_when_the_track_has_none() {
    let mut run = Run::new();
    run.start(track("a", 0.0), playing(0.0));
    for step in 1..=50 {
        run.tick(Playback {
            duration: 100.0,
            ..playing(f64::from(step))
        });
    }
    let submits = run.submits();
    assert_eq!(submits.len(), 1);
    assert_eq!(submits[0].duration_secs, Some(100));
}

#[test]
fn an_unknown_duration_is_neither_counted_nor_sent() {
    let mut run = Run::new();
    run.start(track("a", 0.0), playing(0.0));
    run.listen(0.0, 300);
    assert!(run.actions.is_empty());
}

#[test]
fn now_playing_goes_out_with_the_first_playing_tick() {
    let mut run = Run::new();
    run.start(track("a", 100.0), paused(0.0));
    run.tick(paused(0.0));
    assert_eq!(run.now_playings(), 0);
    run.tick(playing(1.0));
    assert_eq!(run.now_playings(), 1);
    run.listen(1.0, 10);
    assert_eq!(run.now_playings(), 1);
}

#[test]
fn now_playing_is_resent_after_a_long_pause_only() {
    let mut run = Run::new();
    run.start(track("a", 200.0), playing(0.0));
    assert_eq!(run.now_playings(), 1);
    run.tick(paused(0.0));
    run.tick(playing(1.0));
    assert_eq!(run.now_playings(), 1);
    for _ in 0..70 {
        run.tick(paused(1.0));
    }
    run.tick(playing(2.0));
    assert_eq!(run.now_playings(), 2);
}

#[test]
fn now_playing_can_be_switched_off() {
    let mut run = Run::new();
    run.tracker.set_now_playing(false);
    run.start(track("a", 100.0), playing(0.0));
    run.listen(0.0, 50);
    assert_eq!(run.now_playings(), 0);
    assert_eq!(run.submits().len(), 1);
}

#[test]
fn a_short_track_sends_no_now_playing() {
    let mut run = Run::new();
    run.start(track("a", 20.0), playing(0.0));
    run.listen(0.0, 5);
    assert_eq!(run.now_playings(), 0);
}

#[test]
fn nothing_happens_while_scrobbling_is_off_or_nobody_is_connected() {
    let mut off = Run::new();
    off.tracker.set_enabled(false);
    off.start(track("a", 100.0), playing(0.0));
    off.listen(0.0, 60);
    assert!(off.actions.is_empty());
    assert_eq!(off.tracker.live().phase, LivePhase::Idle);

    let mut nobody = Run::new();
    nobody.tracker.set_account(false);
    nobody.start(track("a", 100.0), playing(0.0));
    nobody.listen(0.0, 60);
    assert!(nobody.actions.is_empty());
}

#[test]
fn switching_scrobbling_on_starts_a_fresh_count() {
    let mut run = Run::new();
    run.start(track("a", 100.0), playing(0.0));
    run.listen(0.0, 40);
    run.tracker.set_enabled(false);
    run.tracker.set_enabled(true);
    run.listen(40.0, 20);
    assert!(run.submits().is_empty());
    assert_eq!(run.tracker.live().played, 19);
}

#[test]
fn connecting_mid_track_counts_from_then() {
    let mut run = Run::new();
    run.tracker.set_account(false);
    run.start(track("a", 100.0), playing(0.0));
    run.listen(0.0, 40);
    run.tracker.set_account(true);
    run.listen(40.0, 50);
    assert!(run.submits().is_empty());
    run.listen(90.0, 1);
    assert_eq!(run.submits().len(), 1);
}

#[test]
fn the_start_time_is_when_listening_began_not_when_the_position_was_reached() {
    let mut run = Run::new();
    run.start(track("a", 100.0), playing(60.0));
    run.listen(60.0, 50);
    assert_eq!(run.submits()[0].timestamp, (START_MS / 1000) as i64);
}

#[test]
fn live_shows_whole_seconds() {
    let mut run = Run::new();
    run.start(track("a", 101.0), playing(0.0));
    run.tick(playing(0.9));
    run.tick(playing(1.8));
    let live = run.tracker.live();
    assert_eq!(live.played, 1);
    assert_eq!(live.threshold, 51);
}
