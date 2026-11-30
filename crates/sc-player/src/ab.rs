use crate::types::{AbBound, AbLoop};

pub const AB_MIN_GAP: f64 = 0.2;

pub fn cycle(ab: Option<AbLoop>, pos: f64) -> Option<AbLoop> {
    if !pos.is_finite() {
        return ab;
    }
    let at = pos.max(0.0);
    let Some(ab) = ab else {
        return Some(AbLoop { a: at, b: None });
    };
    if ab.b.is_some() {
        return None;
    }
    if at > ab.a + AB_MIN_GAP {
        return Some(AbLoop {
            a: ab.a,
            b: Some(at),
        });
    }
    if at < ab.a - AB_MIN_GAP {
        return Some(AbLoop {
            a: at,
            b: Some(ab.a),
        });
    }
    None
}

pub fn nudge(ab: Option<AbLoop>, bound: AbBound, value: f64) -> Option<AbLoop> {
    let current = ab?;
    if !value.is_finite() {
        return ab;
    }
    let value = value.max(0.0);
    match bound {
        AbBound::A if current.b.is_some_and(|b| value > b - AB_MIN_GAP) => ab,
        AbBound::A => Some(AbLoop {
            a: value,
            ..current
        }),
        AbBound::B if value < current.a + AB_MIN_GAP => ab,
        AbBound::B => Some(AbLoop {
            b: Some(value),
            ..current
        }),
    }
}
