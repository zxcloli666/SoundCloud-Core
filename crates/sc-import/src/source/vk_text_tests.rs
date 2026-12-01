use crate::source::text::{parse, preview};

fn rows(text: &str) -> Vec<(String, String, Option<u64>)> {
    parse(text)
        .unwrap()
        .tracks
        .into_iter()
        .map(|t| (t.artist, t.title, t.duration_ms))
        .collect()
}

fn row(artist: &str, title: &str, ms: Option<u64>) -> (String, String, Option<u64>) {
    (artist.to_string(), title.to_string(), ms)
}

#[test]
fn web_rows_title_then_artist_with_durations() {
    let text = "\u{41C}\u{43E}\u{44F} \u{43F}\u{435}\u{441}\u{43D}\u{44F}\n\u{41C}\u{430}\u{43A}\u{441} \u{41A}\u{43E}\u{440}\u{436}\n3:45\nBangarang\nSkrillex, Sirah\n3:35\nNumb\nLinkin Park\n3:07\n";
    assert_eq!(
        rows(text),
        vec![
            row(
                "\u{41C}\u{430}\u{43A}\u{441} \u{41A}\u{43E}\u{440}\u{436}",
                "\u{41C}\u{43E}\u{44F} \u{43F}\u{435}\u{441}\u{43D}\u{44F}",
                Some(225_000)
            ),
            row("Skrillex, Sirah", "Bangarang", Some(215_000)),
            row("Linkin Park", "Numb", Some(187_000)),
        ]
    );
    assert!(preview(text).vk);
    assert_eq!(preview(text).count, 3);
}

#[test]
fn explicit_marker_and_feat_lines() {
    let text = "Lose Yourself\nE\nEminem\n5:26\nSicko Mode\nE\nTravis Scott\n5:12\nTitle\nfeat. Someone\nArtist\n2:58\n";
    assert_eq!(
        rows(text),
        vec![
            row("Eminem", "Lose Yourself", Some(326_000)),
            row("Travis Scott", "Sicko Mode", Some(312_000)),
            row("Artist", "Title feat. Someone", Some(178_000)),
        ]
    );
}

#[test]
fn numbers_header_noise_and_hour_durations() {
    let text = "Playlist\nMy music\n1\nIntro\nBoris Brejcha\n1:02:03\n2\nGravity\nBoris Brejcha\n6:10\nShow more\n";
    assert_eq!(
        rows(text),
        vec![
            row("Boris Brejcha", "Intro", Some(3_723_000)),
            row("Boris Brejcha", "Gravity", Some(370_000)),
        ]
    );
}

#[test]
fn mobile_artist_on_top_is_detected_by_repeats() {
    let text = "Boris Brejcha\nGravity\n6:10\nBoris Brejcha\nSpace Diver\n5:40\nBoris Brejcha\nNight Drive\n7:01\n";
    assert_eq!(
        rows(text),
        vec![
            row("Boris Brejcha", "Gravity", Some(370_000)),
            row("Boris Brejcha", "Space Diver", Some(340_000)),
            row("Boris Brejcha", "Night Drive", Some(421_000)),
        ]
    );
}

#[test]
fn old_web_dash_on_its_own_line() {
    let text = "Moby\n\u{2013}\nPorcelain\n4:01\nDaft Punk\n\u{2014}\nOne More Time\n5:20\n";
    assert_eq!(
        rows(text),
        vec![
            row("Moby", "Porcelain", Some(241_000)),
            row("Daft Punk", "One More Time", Some(320_000)),
        ]
    );
}

#[test]
fn one_line_rows_with_durations() {
    let text = "Moby - Porcelain\n4:01\nSkrillex \u{2014} Bangarang\n3:35\n";
    assert_eq!(
        rows(text),
        vec![
            row("Moby", "Porcelain", Some(241_000)),
            row("Skrillex", "Bangarang", Some(215_000)),
        ]
    );
}

#[test]
fn without_durations_numbered_rows() {
    let text = "1\nBangarang\nSkrillex\nE\n2\nNumb\nLinkin Park\n3\nPorcelain\nMoby\n";
    assert_eq!(
        rows(text),
        vec![
            row("Skrillex", "Bangarang", None),
            row("Linkin Park", "Numb", None),
            row("Moby", "Porcelain", None),
        ]
    );
}

#[test]
fn without_durations_blank_separated_pairs() {
    let text = "Bangarang\nSkrillex\n\nNumb\nLinkin Park\n\n\u{41F}\u{43E}\u{43A}\u{430}\n\u{41A}\u{438}\u{43D}\u{43E}\n";
    let found = rows(text);
    assert_eq!(found.len(), 3);
    assert_eq!(found[0], row("Skrillex", "Bangarang", None));
    assert_eq!(
        found[2],
        row(
            "\u{41A}\u{438}\u{43D}\u{43E}",
            "\u{41F}\u{43E}\u{43A}\u{430}",
            None
        )
    );
}

#[test]
fn plain_lists_are_untouched() {
    let text = "Boris Brejcha - Gravity\n1. Daft Punk \u{2013} One More Time\nOnly A Title\nMoby\tPorcelain\n";
    assert!(!preview(text).vk);
    assert_eq!(preview(text).count, 4);
    assert_eq!(rows("Moby - Porcelain\n\nSkrillex - Bangarang\n").len(), 2);
    assert!(!preview("A\nB\nC\n").vk);
}
