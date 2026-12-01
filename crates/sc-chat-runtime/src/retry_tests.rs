use super::*;

#[test]
fn spread_stays_within_a_fifth_of_the_pause() {
    assert_eq!(spread(1_000, 0), 800);
    assert_eq!(spread(1_000, 400), 1_200);
    assert_eq!(spread(1_000, 9_999), 1_200);
}

#[test]
fn backoff_doubles_up_to_a_minute_within_a_fifth_either_way() {
    for (failures, base) in [
        (1, 2_000),
        (2, 4_000),
        (3, 8_000),
        (4, 16_000),
        (6, 60_000),
        (40, 60_000),
    ] {
        let pause = backoff(failures);
        assert!(
            pause >= base * 4 / 5 && pause <= base * 6 / 5,
            "{failures}: {pause}"
        );
    }
}

#[test]
fn backoff_never_passes_a_minute() {
    for _ in 0..200 {
        assert!(backoff(40) <= 60_000);
    }
}

#[test]
fn a_busy_answer_waits_at_least_two_seconds_give_or_take_a_fifth() {
    for _ in 0..20 {
        let short = busy(1_000);
        assert!((1_600..=2_400).contains(&short), "{short}");
        let long = busy(10_000);
        assert!((8_000..=12_000).contains(&long), "{long}");
    }
    assert!(busy(0) >= 1_600);
    assert!(busy(30_000) >= 24_000);
}

#[test]
fn the_first_clock_miss_retries_at_once_and_a_repeated_one_backs_off() {
    assert_eq!(clock(1), 0);
    assert!(clock(2) >= 3_200);
    assert!(clock(9) <= 60_000);
}

#[test]
fn jitter_stays_within_its_bound() {
    assert_eq!(jitter(0), 0);
    for _ in 0..200 {
        assert!(jitter(10) <= 10);
    }
}
