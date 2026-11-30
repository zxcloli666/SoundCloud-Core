use crate::curve::{Point, band_at, band_x, clamp_gain, curve_path, curve_points, gain_at, gain_y};

fn ys(path: &str) -> Vec<f64> {
    path.split(['M', 'C', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| part.parse::<f64>().unwrap())
        .skip(1)
        .step_by(2)
        .collect()
}

#[test]
fn a_pointer_maps_to_the_nearest_band_and_a_half_decibel_step() {
    assert_eq!(band_at(-0.2), 0);
    assert_eq!(band_at(band_x(4)), 4);
    assert_eq!(band_at(1.4), 9);
    assert_eq!(gain_at(0.0), 12.0);
    assert_eq!(gain_at(0.5), 0.0);
    assert_eq!(gain_at(1.0), -12.0);
    assert_eq!(gain_at(gain_y(3.5)), 3.5);
    assert_eq!(clamp_gain(40.0), 12.0);
    assert_eq!(clamp_gain(1.3), 1.5);
}

#[test]
fn a_flat_equalizer_draws_a_straight_line_across_the_middle() {
    let points = curve_points(&[0.0; 10], 400.0, 100.0);
    assert_eq!(points.len(), 12);
    assert!(points.iter().all(|point| point.y == 50.0));
    let line = ys(&curve_path(&points));
    assert_eq!(line.len(), 34);
    assert!(line.iter().all(|y| *y == 50.0));
}

#[test]
fn the_curve_never_swings_past_its_points() {
    let gains = [12.0, 12.0, -12.0, -12.0, 0.0, 12.0, -12.0, 12.0, 0.0, 0.0];
    let line = ys(&curve_path(&curve_points(&gains, 400.0, 100.0)));
    assert!(line.iter().all(|y| (0.0..=100.0).contains(y)), "{line:?}");
}

#[test]
fn the_curve_starts_at_the_left_edge_and_ends_at_the_right_one() {
    let points = curve_points(
        &[3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -6.0],
        400.0,
        100.0,
    );
    assert_eq!(
        points[0],
        Point {
            x: 0.0,
            y: gain_y(3.0) * 100.0
        }
    );
    assert_eq!(
        points[11],
        Point {
            x: 400.0,
            y: gain_y(-6.0) * 100.0
        }
    );
    assert!(curve_path(&points).starts_with("M0 37.5C"));
}

#[test]
fn nothing_to_draw_gives_an_empty_path() {
    assert!(curve_points(&[], 400.0, 100.0).is_empty());
    assert_eq!(curve_path(&[]), "");
}
