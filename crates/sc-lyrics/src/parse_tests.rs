use crate::parse::parse_lrc;

fn near(left: f64, right: f64) {
    assert!((left - right).abs() < 1e-9, "{left} is not {right}");
}

#[test]
fn tags_fractions_and_stacked_times_become_sorted_lines() {
    let lines = parse_lrc(
        "[ar:Someone]\n[00:03.5][01:10:25]again\n[00:01.50]hello\r\n[00:02]\n[00:05.05] last ",
    );
    let times: Vec<f64> = lines.iter().map(|line| line.time).collect();
    let texts: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(texts, ["hello", "", "again", "last", "again"]);
    near(times[0], 1.5);
    near(times[2], 3.5);
    near(times[3], 5.05);
    near(times[4], 70.25);
}

#[test]
fn the_offset_tag_moves_every_time_and_stays_above_zero() {
    let lines = parse_lrc("[offset: +500]\n[00:00.20]a\n[00:02.00]b");
    near(lines[0].time, 0.0);
    near(lines[1].time, 1.5);
    let later = parse_lrc("[OFFSET:-1000]\n[00:01.00]a");
    near(later[0].time, 2.0);
}

#[test]
fn word_stamps_make_words_when_they_cover_the_whole_line() {
    let lines = parse_lrc("[00:01.00]<00:01.00>one <00:01.50>two<00:02.00>");
    let words = lines[0].words.as_ref().unwrap();
    assert_eq!(lines[0].text, "one two");
    assert_eq!(words.stamps.len(), 2);
    assert_eq!(words.stamps[1].at, 4);
    near(words.end, 2.0);
}

#[test]
fn broken_word_stamps_are_dropped_with_the_tags() {
    let short = parse_lrc("[00:01.00]<00:01.00>one two");
    assert_eq!(short[0].text, "one two");
    assert!(short[0].words.is_none());
    let backwards = parse_lrc("[00:01.00]<00:02.00>one <00:01.00>two<00:03.00>");
    assert!(backwards[0].words.is_none());
    let stacked = parse_lrc("[00:01.00][00:09.00]<00:01.00>a <00:02.00>b<00:03.00>");
    assert!(stacked.iter().all(|line| line.words.is_none()));
}

#[test]
fn word_stamps_count_characters_not_bytes() {
    let lines = parse_lrc("[00:01.00]<00:01.00>да <00:02.00>нет<00:03.00>");
    let words = lines[0].words.as_ref().unwrap();
    assert_eq!(words.stamps[1].at, 3);
}

#[test]
fn bad_stamps_are_not_times() {
    assert!(parse_lrc("[0:1.00]x\n[00:01.0000]y\n[00:1]z").is_empty());
}
