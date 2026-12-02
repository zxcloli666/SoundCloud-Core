use crate::sleep::fade_gain;

fn near(left: f64, right: f64) -> bool {
    (left - right).abs() < 1e-9
}

#[test]
fn the_fade_is_flat_outside_the_window_and_squares_inside_it() {
    assert_eq!(fade_gain(60_000.0), 1.0);
    assert_eq!(fade_gain(15_000.0), 1.0);
    assert!(near(fade_gain(10_000.0), 4.0 / 9.0));
    assert!(near(fade_gain(5_000.0), 1.0 / 9.0));
    assert_eq!(fade_gain(0.0), 0.0);
    assert_eq!(fade_gain(-200.0), 0.0);
}
