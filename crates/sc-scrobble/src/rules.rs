pub const MIN_TRACK_SEC: f64 = 30.0;
const MAX_THRESHOLD_SEC: f64 = 240.0;
const MAX_STEP_SEC: f64 = 1.5;
const RESTART_WINDOW_SEC: f64 = 3.0;
const RESTART_JUMP_SEC: f64 = 10.0;
pub const NOW_PLAYING_RESEND_MS: u64 = 60_000;

pub fn threshold(duration: f64) -> f64 {
    (duration / 2.0).min(MAX_THRESHOLD_SEC)
}

pub fn is_long_enough(duration: f64) -> bool {
    duration > MIN_TRACK_SEC
}

pub fn played_step(last: f64, pos: f64) -> f64 {
    let step = pos - last;
    if step > 0.0 && step <= MAX_STEP_SEC {
        step
    } else {
        0.0
    }
}

pub fn is_restart(last: f64, pos: f64) -> bool {
    pos <= RESTART_WINDOW_SEC && last - pos >= RESTART_JUMP_SEC
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_is_half_up_to_four_minutes() {
        assert_eq!(threshold(100.0), 50.0);
        assert_eq!(threshold(480.0), 240.0);
        assert_eq!(threshold(900.0), 240.0);
    }

    #[test]
    fn tracks_of_thirty_seconds_or_less_do_not_count() {
        assert!(!is_long_enough(30.0));
        assert!(!is_long_enough(0.0));
        assert!(is_long_enough(30.5));
    }

    #[test]
    fn only_a_small_forward_step_is_listening_time() {
        assert_eq!(played_step(10.0, 10.5), 0.5);
        assert_eq!(played_step(10.0, 11.5), 1.5);
        assert_eq!(played_step(10.0, 12.0), 0.0);
        assert_eq!(played_step(10.0, 10.0), 0.0);
        assert_eq!(played_step(10.0, 5.0), 0.0);
    }

    #[test]
    fn a_restart_is_a_jump_back_to_the_start() {
        assert!(is_restart(120.0, 1.0));
        assert!(is_restart(13.0, 3.0));
        assert!(!is_restart(12.0, 3.0));
        assert!(!is_restart(120.0, 40.0));
        assert!(!is_restart(120.0, 3.5));
    }
}
