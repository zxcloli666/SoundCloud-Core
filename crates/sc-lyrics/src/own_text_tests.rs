use crate::own_text::{MAX_BYTES, check, input_of, length_label, normalize, preview};
use crate::view::OwnKind;

#[test]
fn text_without_times_is_plain_lyrics() {
    let verdict = check("first line\r\nsecond line\n\n");
    assert_eq!(verdict.kind, OwnKind::Plain);
    assert_eq!(verdict.lines, 2);
    assert!(verdict.can_save);
    let input = input_of(" first\r\nsecond ", &check(" first\r\nsecond "));
    assert_eq!(input.plain_text.as_deref(), Some("first\nsecond"));
    assert_eq!(input.synced_lrc, None);
}

#[test]
fn timed_lines_with_tags_and_stacked_stamps_are_synced_lyrics() {
    let lrc = "[ar:Someone]\n[ti:Song]\n[00:01.50]hello\n[00:03.00][01:10:5]again\n[00:05]";
    let verdict = check(lrc);
    assert_eq!(verdict.kind, OwnKind::Synced);
    assert_eq!(verdict.bad_line, None);
    assert_eq!(verdict.lines, 3);
    assert!(verdict.can_save);
    assert_eq!(input_of(lrc, &verdict).synced_lrc.as_deref(), Some(lrc));
}

#[test]
fn an_untimed_line_in_lrc_is_named_by_its_line_in_the_box() {
    let verdict = check("\n\n[00:01.00]one\nloose words\n[00:03.00]three");
    assert_eq!(verdict.kind, OwnKind::Synced);
    assert_eq!(verdict.bad_line, Some(4));
    assert!(!verdict.can_save);
}

#[test]
fn impossible_stamps_are_not_times() {
    assert_eq!(check("[00:01.00]ok\n[00:61.00]late").bad_line, Some(2));
    assert_eq!(check("[00:01.00]ok\n[00:01.0000]long").bad_line, Some(2));
}

#[test]
fn lrc_where_no_timed_line_has_words_cannot_be_saved() {
    let verdict = check("[00:01.00]\n[00:02.00]  ");
    assert!(verdict.silent);
    assert!(!verdict.can_save);
}

#[test]
fn empty_and_oversized_text_cannot_be_saved() {
    assert_eq!(check("  \n ").kind, OwnKind::Empty);
    assert!(!check("").can_save);
    let huge = check(&"я".repeat(MAX_BYTES / 2 + 1));
    assert!(huge.too_long);
    assert!(!huge.can_save);
}

#[test]
fn preview_drops_times_and_blank_lines() {
    assert_eq!(
        preview(Some("[00:01.00]one\n[00:02.00]\n[00:03.00]two"), None, 4),
        ["one", "two"]
    );
    assert_eq!(preview(None, Some("a\n\nb\nc"), 2), ["a", "b"]);
}

#[test]
fn track_length_reads_as_minutes_and_seconds() {
    assert_eq!(length_label(Some(221.4)), "3:41");
    assert_eq!(length_label(None), "");
    assert_eq!(length_label(Some(0.0)), "");
    assert_eq!(normalize(" a\r\nb\rc "), "a\nb\nc");
}
