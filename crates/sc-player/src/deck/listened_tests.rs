use super::listened::{HistoryOutcome, Meter, Report};

fn play(meter: &mut Meter, from: f64, seconds: u64, rate: f64, at: u64) {
    for step in 1..=seconds * 10 {
        meter.tick(
            from + step as f64 * rate / 10.0,
            at + step * 100,
            rate,
            true,
        );
    }
}

fn known(meter: &mut Meter, token: u64, id: &str) {
    assert!(
        meter
            .identify(token, HistoryOutcome::Resolved(Some(id.to_owned())))
            .is_empty()
    );
}

fn server(id: &str, ms: u64) -> Report {
    Report::Server(id.to_owned(), ms)
}

#[test]
fn only_playing_time_counts_and_the_total_goes_out_once_on_flush() {
    let mut meter = Meter::default();
    meter.begin(1);
    known(&mut meter, 1, "h1");
    meter.tick(0.0, 0, 1.0, true);
    play(&mut meter, 0.0, 5, 1.0, 0);
    assert_eq!(meter.flush(), Some(server("h1", 5000)));
    assert_eq!(meter.listened_ms(), 5000);
    assert_eq!(meter.flush(), None);
}

#[test]
fn a_seek_jump_and_a_paused_stretch_add_nothing() {
    let mut meter = Meter::default();
    meter.begin(1);
    known(&mut meter, 1, "h1");
    play(&mut meter, 0.0, 3, 1.0, 0);
    meter.tick(120.0, 3100, 1.0, true);
    play(&mut meter, 120.0, 2, 1.0, 3100);
    meter.tick(122.0, 60_000, 1.0, true);
    meter.tick(122.1, 60_100, 1.0, false);
    assert_eq!(meter.flush(), Some(server("h1", 5000)));
}

#[test]
fn late_ticks_still_count_the_audio_heard_between_them() {
    let mut meter = Meter::default();
    meter.begin(1);
    known(&mut meter, 1, "h1");
    meter.tick(0.0, 0, 1.0, true);
    meter.tick(1.5, 1500, 1.0, true);
    meter.tick(2.0, 4000, 1.0, true);
    assert_eq!(meter.flush(), Some(server("h1", 2000)));
}

#[test]
fn a_position_that_moves_in_jerks_still_counts_all_of_it() {
    let mut meter = Meter::default();
    meter.begin(1);
    known(&mut meter, 1, "h1");
    meter.tick(0.0, 0, 1.0, true);
    meter.tick(0.005, 250, 1.0, true);
    meter.tick(0.5, 500, 1.0, true);
    meter.tick(0.505, 750, 1.0, true);
    meter.tick(1.0, 1000, 1.0, true);
    assert_eq!(meter.flush(), Some(server("h1", 1000)));
}

#[test]
fn ticks_faster_than_the_position_moves_still_count_all_of_it() {
    let mut meter = Meter::default();
    meter.begin(1);
    known(&mut meter, 1, "h1");
    meter.tick(0.0, 0, 1.0, true);
    for step in 1..=30u64 {
        let pos = (step / 4) as f64 * 0.2;
        meter.tick(pos, step * 50, 1.0, true);
    }
    assert_eq!(meter.flush(), Some(server("h1", 1400)));
}

#[test]
fn a_burst_after_a_starved_stretch_counts_but_a_rebased_seek_does_not() {
    let mut meter = Meter::default();
    meter.begin(1);
    known(&mut meter, 1, "h1");
    meter.tick(0.0, 0, 1.0, true);
    meter.tick(0.05, 250, 1.0, true);
    meter.tick(0.1, 500, 1.0, true);
    meter.tick(0.75, 750, 1.0, true);
    meter.rebase(60.0, 800);
    meter.tick(60.25, 1050, 1.0, true);
    assert_eq!(meter.flush(), Some(server("h1", 1000)));
}

#[test]
fn a_faster_rate_does_not_inflate_the_time() {
    let mut meter = Meter::default();
    meter.begin(1);
    known(&mut meter, 1, "h1");
    play(&mut meter, 0.0, 4, 2.0, 0);
    assert_eq!(meter.flush(), Some(server("h1", 4000)));
}

#[test]
fn a_snapshot_then_a_flush_send_growing_totals_and_nothing_twice() {
    let mut meter = Meter::default();
    meter.begin(1);
    known(&mut meter, 1, "h1");
    play(&mut meter, 0.0, 2, 1.0, 0);
    assert_eq!(meter.snapshot(), Some(server("h1", 2000)));
    assert_eq!(meter.snapshot(), None);
    play(&mut meter, 2.0, 2, 1.0, 2000);
    assert_eq!(meter.flush(), Some(server("h1", 4000)));
}

#[test]
fn a_reload_that_gets_the_same_history_id_keeps_counting_from_the_old_total() {
    let mut meter = Meter::default();
    meter.begin(1);
    known(&mut meter, 1, "h1");
    play(&mut meter, 0.0, 3, 1.0, 0);
    assert_eq!(meter.begin(2), Some(server("h1", 3000)));
    known(&mut meter, 2, "h1");
    play(&mut meter, 0.0, 2, 1.0, 0);
    assert_eq!(meter.listened_ms(), 1900);
    assert_eq!(meter.flush(), Some(server("h1", 4900)));
    assert_eq!(meter.listened_ms(), 1900);
}

#[test]
fn an_entry_without_a_history_id_sends_nothing() {
    let mut meter = Meter::default();
    meter.begin(1);
    assert!(meter.identify(1, HistoryOutcome::Resolved(None)).is_empty());
    play(&mut meter, 0.0, 3, 1.0, 0);
    assert_eq!(meter.flush(), None);
}

#[test]
fn time_counted_before_the_id_lands_goes_out_when_it_lands() {
    let mut meter = Meter::default();
    meter.begin(1);
    play(&mut meter, 0.0, 2, 1.0, 0);
    assert_eq!(meter.snapshot(), None);
    assert_eq!(meter.flush(), None);
    assert_eq!(meter.listened_ms(), 2000);
    meter.begin(2);
    assert_eq!(
        meter.identify(1, HistoryOutcome::Resolved(Some("h1".to_owned()))),
        vec![server("h1", 2000)]
    );
    assert!(
        meter
            .identify(1, HistoryOutcome::Resolved(Some("h1".to_owned())))
            .is_empty()
    );
}

#[test]
fn queued_history_keeps_counting_and_emits_queued_reports() {
    let mut meter = Meter::default();
    meter.begin(1);
    assert!(
        meter
            .identify(1, HistoryOutcome::Queued("local-1".to_owned()))
            .is_empty()
    );
    play(&mut meter, 0.0, 4, 1.0, 0);
    assert_eq!(meter.listened_ms(), 4000);
    assert_eq!(
        meter.snapshot(),
        Some(Report::Queued("local-1".to_owned(), 4000))
    );
    play(&mut meter, 4.0, 2, 1.0, 4000);
    assert_eq!(
        meter.flush(),
        Some(Report::Queued("local-1".to_owned(), 6000))
    );
    assert_eq!(meter.listened_ms(), 6000);
}
