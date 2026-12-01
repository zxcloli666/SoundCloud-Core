use crate::offsets::{OFFSET_KEEP, OFFSET_MAX, Offsets, clamp_offset, step_offset};

#[test]
fn a_step_moves_by_half_a_second_and_stops_at_the_limit() {
    assert_eq!(step_offset(0.0, 1), 0.5);
    assert_eq!(step_offset(0.5, -1), 0.0);
    assert_eq!(step_offset(OFFSET_MAX, 1), OFFSET_MAX);
    assert_eq!(clamp_offset(0.1 + 0.2), 0.3);
    assert_eq!(clamp_offset(-0.25), -0.2);
}

#[test]
fn offsets_are_per_track_zero_removes_and_old_ones_fall_off() {
    let mut offsets = Offsets::default();
    offsets.set("soundcloud:tracks:1", 1.0);
    offsets.set("soundcloud:tracks:2", -0.5);
    assert_eq!(offsets.get("soundcloud:tracks:1"), 1.0);
    assert_eq!(offsets.get("soundcloud:tracks:2"), -0.5);
    offsets.set("soundcloud:tracks:1", 0.0);
    assert_eq!(offsets.entries.len(), 1);
    assert_eq!(offsets.get("soundcloud:tracks:1"), 0.0);
    let mut many = Offsets::default();
    for at in 0..OFFSET_KEEP + 5 {
        many.set(&format!("t{at}"), 1.0);
    }
    assert_eq!(many.entries.len(), OFFSET_KEEP);
    assert_eq!(many.get("t0"), 0.0);
    assert_eq!(many.get("t5"), 1.0);
}
