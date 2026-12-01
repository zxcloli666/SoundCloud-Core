use crate::active::{locate, sung};
use crate::display::{build, progress, shift};
use crate::parse::parse_lrc;
use crate::timeline;
use crate::view::Span;

fn shown(lrc: &str, offset: f64) -> crate::display::Display {
    build(&shift(&parse_lrc(lrc), offset))
}

#[test]
fn a_long_gap_gets_a_pause_row_and_an_early_start_gets_one_at_the_top() {
    let display = shown("[00:08.00]first\n[00:10.00]second\n[00:30.00]third", 0.0);
    let kinds: Vec<(bool, f64)> = display
        .lines
        .iter()
        .map(|line| (line.pause, (line.time * 100.0).round() / 100.0))
        .collect();
    assert_eq!(kinds[0], (true, 0.05));
    assert_eq!(kinds[1], (false, 8.0));
    assert_eq!(kinds[2], (false, 10.0));
    assert!(kinds[3].0);
    assert!(display.lines[3].time > 10.0 && display.lines[3].time < 30.0);
    assert_eq!(display.lines.len(), 5);
}

#[test]
fn a_blank_line_ends_the_sung_text_for_the_discord_line() {
    let display = shown("[00:10.00]first\n[00:12.00]\n[00:14.00]second", 0.0);
    assert_eq!(display.lines.len(), 3);
    let at = |pos: f64| {
        let here = locate(&display, pos, true);
        sung(&display, here.line, pos)
    };
    assert_eq!(at(11.0).as_deref(), Some("first"));
    assert_eq!(at(13.0), None);
    assert_eq!(at(14.5).as_deref(), Some("second"));
    assert_eq!(at(1.0), None);
}

#[test]
fn an_offset_moves_lines_words_and_ends_together() {
    let lrc = "[00:10.00]<00:10.00>one <00:11.00>two<00:12.00>";
    let plain = shown(lrc, 0.0);
    let moved = shown(lrc, 2.0);
    let first = &plain.lines[1];
    let second = &moved.lines[1];
    assert!(first.words && second.words);
    for (before, after) in first.marks.iter().zip(&second.marks) {
        assert!((after.t - before.t - 2.0).abs() < 1e-9);
        assert_eq!(after.p, before.p);
    }
    assert!((second.time - 12.0).abs() < 1e-9);
}

#[test]
fn a_negative_offset_never_goes_below_zero() {
    let display = shown("[00:00.20]a\n[00:10.00]b", -1.0);
    let spoken: Vec<f64> = display
        .lines
        .iter()
        .filter(|line| !line.pause)
        .map(|line| line.time)
        .collect();
    assert_eq!(spoken, [0.0, 9.0]);
}

#[test]
fn word_marks_sweep_by_visible_characters() {
    let display = shown("[00:01.00]<00:01.00>ab <00:02.00>cd<00:04.00>", 0.0);
    let marks = &display.lines[0].marks;
    assert_eq!(marks.len(), 3);
    assert_eq!(marks[1].p, 0.5);
    assert_eq!(progress(marks, 0.5), 0.0);
    assert_eq!(progress(marks, 1.5), 0.25);
    assert_eq!(progress(marks, 3.0), 0.75);
    assert_eq!(progress(marks, 9.0), 1.0);
}

#[test]
fn a_plain_line_sweeps_over_its_span_or_the_gap() {
    let display = shown("[00:01.00]abcd\n[00:02.00]efgh", 0.0);
    let marks = &display.lines[0].marks;
    assert_eq!(marks[0].t, 1.0);
    assert!((marks[1].t - 2.0).abs() < 1e-9);
    let last = &display.lines[1].marks;
    assert!((last[1].t - (2.0 + 4.0 * 0.12 + 1.0)).abs() < 1e-9);
}

#[test]
fn the_active_line_and_word_follow_the_position() {
    let display = shown(
        "[00:01.00]<00:01.00>one <00:02.00>two<00:03.00>\n[00:05.00]next",
        0.0,
    );
    let at = |pos: f64, words: bool| locate(&display, pos, words);
    assert_eq!(at(0.5, true).line, None);
    assert_eq!(at(0.5, true).next, Some(1.0));
    assert_eq!(at(1.5, true).line, Some(0));
    assert_eq!(at(1.5, true).word, Some(0));
    assert_eq!(at(1.5, true).next, Some(2.0));
    assert_eq!(at(2.5, true).word, Some(1));
    assert_eq!(at(3.5, true).word, None);
    assert_eq!(at(1.5, false).word, None);
    assert_eq!(at(1.5, false).next, Some(5.0));
    assert_eq!(at(5.0, true).line, Some(1));
    assert_eq!(at(9.0, true).next, None);
}

#[test]
fn the_comment_window_is_two_seconds_around_the_stamp() {
    let stamps = [1_000, 5_000, 5_500, 20_000];
    let at = |pos: f64| timeline::locate(&stamps, pos, true);
    let early = at(0.0);
    assert_eq!(early.active, None);
    assert_eq!(early.shown, Some(Span { from: 0, to: 1 }));
    assert_eq!(early.next, Some(1.0));
    let mid = at(4.0);
    assert_eq!(mid.active, Some(0));
    assert_eq!(mid.shown, Some(Span { from: 1, to: 3 }));
    let gap = at(10.0);
    assert_eq!(gap.active, Some(2));
    assert_eq!(gap.shown, None);
    assert_eq!(gap.next, Some(18.0));
    let late = at(22.5);
    assert_eq!(late.shown, None);
    assert_eq!(late.next, None);
    assert_eq!(timeline::locate(&stamps, 4.0, false).shown, None);
}
