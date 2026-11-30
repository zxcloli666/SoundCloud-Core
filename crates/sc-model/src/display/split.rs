use std::sync::LazyLock;

use regex::Regex;

pub const TITLE_SEPARATORS: [&str; 7] = [" - ", " — ", " – ", " -- ", " ‒ ", " − ", " ─ "];

static SPLITTER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?iu)\s*[,;]\s*|\s+(?:x|х|×|✕|✖|⨯|\+|vs\.?|&|and|w/|feat\.?|ft\.?|featuring|/)\s+")
        .unwrap()
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NamePart<'a> {
    pub text: &'a str,
    pub start: usize,
    pub end: usize,
}

pub fn split_names_with_offsets(s: &str) -> Vec<NamePart<'_>> {
    let mut parts = Vec::new();
    let mut cursor = 0;
    for found in SPLITTER.find_iter(s) {
        push_trimmed(&mut parts, s, cursor, found.start());
        cursor = found.end();
    }
    push_trimmed(&mut parts, s, cursor, s.len());
    parts
}

pub fn split_names(s: &str) -> Vec<String> {
    split_names_with_offsets(s)
        .into_iter()
        .map(|part| part.text.to_string())
        .collect()
}

fn push_trimmed<'a>(parts: &mut Vec<NamePart<'a>>, s: &'a str, from: usize, to: usize) {
    let slice = &s[from..to];
    let trimmed = slice.trim();
    if trimmed.is_empty() {
        return;
    }
    let start = from + (slice.len() - slice.trim_start().len());
    parts.push(NamePart {
        text: trimmed,
        start,
        end: start + trimmed.len(),
    });
}

#[cfg(test)]
mod tests {
    use super::{TITLE_SEPARATORS, split_names, split_names_with_offsets};

    #[test]
    fn commas_and_semicolons_always_split() {
        assert_eq!(split_names("a,b"), ["a", "b"]);
        assert_eq!(split_names("a ; b ,c"), ["a", "b", "c"]);
    }

    #[test]
    fn word_joiners_split_only_when_spaced() {
        assert_eq!(split_names("A x B"), ["A", "B"]);
        assert_eq!(split_names("A х B"), ["A", "B"]);
        assert_eq!(split_names("A × B ✕ C"), ["A", "B", "C"]);
        assert_eq!(split_names("A + B"), ["A", "B"]);
        assert_eq!(split_names("A vs. B vs C"), ["A", "B", "C"]);
        assert_eq!(split_names("A & B and C"), ["A", "B", "C"]);
        assert_eq!(split_names("A w/ B"), ["A", "B"]);
        assert_eq!(
            split_names("A feat. B ft B2 featuring C"),
            ["A", "B", "B2", "C"]
        );
        assert_eq!(split_names("A / B"), ["A", "B"]);
    }

    #[test]
    fn unspaced_joiners_stay_inside_names() {
        assert_eq!(split_names("AC/DC"), ["AC/DC"]);
        assert_eq!(split_names("She&Him"), ["She&Him"]);
        assert_eq!(split_names("Axwell"), ["Axwell"]);
        assert_eq!(split_names("Andy"), ["Andy"]);
        assert_eq!(split_names("X-ray"), ["X-ray"]);
    }

    #[test]
    fn joiners_are_case_insensitive() {
        assert_eq!(split_names("A X B"), ["A", "B"]);
        assert_eq!(split_names("A Х B"), ["A", "B"]);
        assert_eq!(split_names("A FEAT. B"), ["A", "B"]);
    }

    #[test]
    fn empty_pieces_are_dropped() {
        assert_eq!(split_names(""), Vec::<String>::new());
        assert_eq!(split_names(" , ; "), Vec::<String>::new());
        assert_eq!(split_names(",a,,b,"), ["a", "b"]);
    }

    #[test]
    fn offsets_point_into_the_source() {
        let raw = "Tyler, The Creator & Kali";
        let parts = split_names_with_offsets(raw);
        assert_eq!(parts.len(), 3);
        for part in &parts {
            assert_eq!(&raw[part.start..part.end], part.text);
        }
        assert_eq!(&raw[parts[0].start..parts[1].end], "Tyler, The Creator");
    }

    #[test]
    fn offsets_survive_multibyte_names() {
        let raw = "МОКЕРИ , Psychosis";
        let parts = split_names_with_offsets(raw);
        assert_eq!(parts[0].text, "МОКЕРИ");
        assert_eq!(parts[1].text, "Psychosis");
        assert_eq!(&raw[parts[1].start..parts[1].end], "Psychosis");
    }

    #[test]
    fn title_separators_are_the_seven_dashes() {
        assert_eq!(TITLE_SEPARATORS.len(), 7);
        assert!(
            TITLE_SEPARATORS
                .iter()
                .all(|s| s.starts_with(' ') && s.ends_with(' '))
        );
    }
}
