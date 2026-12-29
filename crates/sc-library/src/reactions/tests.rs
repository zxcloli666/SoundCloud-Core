use super::*;

#[test]
fn marks_checked_drops_expired_on_sweep() {
    let mut marks = Marks::default();
    let t0 = Instant::now();
    marks.record_check("soundcloud:users:old".into(), t0);
    marks.record_check(
        "soundcloud:users:fresh".into(),
        t0 + CHECK_FRESH - Duration::from_secs(5),
    );
    marks.sweep(t0 + CHECK_FRESH + Duration::from_secs(1), &HashSet::new());
    assert!(!marks.checked.contains_key("soundcloud:users:old"));
    assert!(marks.checked.contains_key("soundcloud:users:fresh"));
}

#[test]
fn marks_touched_keeps_live_and_writing_across_sweep_and_trim() {
    let mut marks = Marks::default();
    let t0 = Instant::now();
    marks.writing.insert("soundcloud:tracks:writing".into());
    marks.mark_touched("soundcloud:tracks:writing".into(), t0);
    marks.mark_touched("soundcloud:tracks:live".into(), t0);
    marks.mark_touched("soundcloud:tracks:gone".into(), t0);
    for i in 0..5000u64 {
        marks.mark_touched(
            format!("soundcloud:tracks:pad:{i:06}"),
            t0 + Duration::from_millis(i + 1),
        );
    }
    assert!(marks.is_touched("soundcloud:tracks:writing"));
    assert!(!marks.is_touched("soundcloud:tracks:gone"));
    let live = HashSet::from(["soundcloud:tracks:live".to_string()]);
    marks.mark_touched("soundcloud:tracks:live".into(), t0);
    marks.sweep(t0 + TOUCHED_TTL + Duration::from_secs(10), &live);
    assert!(marks.is_touched("soundcloud:tracks:writing"));
    assert!(marks.is_touched("soundcloud:tracks:live"));
    assert!(!marks.is_touched("soundcloud:tracks:pad:004999"));
}
