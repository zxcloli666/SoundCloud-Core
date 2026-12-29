use std::fmt::Write;

use serde::Serialize;

use crate::presets::{EQ_BAND_COUNT, EQ_MAX_GAIN, EQ_MIN_GAIN};

pub const GAIN_STEP: f64 = 0.5;
pub const CURVE_WIDTH: f64 = 400.0;
pub const CURVE_HEIGHT: f64 = 100.0;

const BANDS: f64 = EQ_BAND_COUNT as f64;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-types", derive(ts_rs::TS))]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

pub fn band_x(band: usize) -> f64 {
    (band as f64 + 0.5) / BANDS
}

pub fn gain_y(gain: f64) -> f64 {
    (EQ_MAX_GAIN - gain) / (EQ_MAX_GAIN - EQ_MIN_GAIN)
}

pub fn band_at(x: f64) -> usize {
    (x * BANDS).floor().clamp(0.0, BANDS - 1.0) as usize
}

pub fn clamp_gain(gain: f64) -> f64 {
    let stepped = (gain / GAIN_STEP + 0.5).floor() * GAIN_STEP;
    stepped.clamp(EQ_MIN_GAIN, EQ_MAX_GAIN)
}

pub fn gain_at(y: f64) -> f64 {
    clamp_gain(EQ_MAX_GAIN - y * (EQ_MAX_GAIN - EQ_MIN_GAIN))
}

pub fn curve_points(gains: &[f64], width: f64, height: f64) -> Vec<Point> {
    let dots: Vec<Point> = gains
        .iter()
        .enumerate()
        .map(|(band, gain)| Point {
            x: band_x(band) * width,
            y: gain_y(*gain) * height,
        })
        .collect();
    let (Some(first), Some(last)) = (dots.first(), dots.last()) else {
        return Vec::new();
    };
    let start = Point { x: 0.0, y: first.y };
    let end = Point {
        x: width,
        y: last.y,
    };
    std::iter::once(start)
        .chain(dots.iter().copied())
        .chain(std::iter::once(end))
        .collect()
}

pub fn curve_path(points: &[Point]) -> String {
    let Some(first) = points.first() else {
        return String::new();
    };
    let slope = slopes(points);
    let mut path = format!("M{} {}", round(first.x), round(first.y));
    for (at, pair) in points.windows(2).enumerate() {
        let (from, to) = (pair[0], pair[1]);
        let third = (to.x - from.x) / 3.0;
        let _ = write!(
            path,
            "C{} {} {} {} {} {}",
            round(from.x + third),
            round(from.y + slope[at] * third),
            round(to.x - third),
            round(to.y - slope[at + 1] * third),
            round(to.x),
            round(to.y),
        );
    }
    path
}

fn slopes(points: &[Point]) -> Vec<f64> {
    let steps: Vec<f64> = points
        .windows(2)
        .map(|pair| (pair[1].y - pair[0].y) / (pair[1].x - pair[0].x))
        .collect();
    (0..points.len())
        .map(|at| {
            let before = at.checked_sub(1).and_then(|at| steps.get(at)).copied();
            let after = steps.get(at).copied();
            match (before, after) {
                (None, Some(after)) => after,
                (Some(before), None) => before,
                (Some(before), Some(after)) if before * after > 0.0 => {
                    2.0 * before * after / (before + after)
                }
                _ => 0.0,
            }
        })
        .collect()
}

fn round(value: f64) -> f64 {
    (value * 100.0 + 0.5).floor() / 100.0 + 0.0
}
