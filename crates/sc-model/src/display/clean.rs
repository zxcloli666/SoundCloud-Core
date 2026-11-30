use std::sync::LazyLock;

use regex::{Captures, Regex};

use super::fold::is_letter;

const ROLE_TAG_HEAD: &[&str] = &[
    "cover",
    "covers",
    "remix",
    "rmx",
    "edit",
    "version",
    "mix",
    "feat",
    "feat.",
    "ft",
    "ft.",
    "featuring",
    "prod",
    "prod.",
    "produced",
    "with",
    "vs",
    "vs.",
    "instrumental",
    "acoustic",
    "live",
    "demo",
    "bootleg",
    "flip",
    "mashup",
    "original",
    "extended",
    "radio",
    "free",
    "official",
    "premiere",
    "exclusive",
    "lyrics",
    "lyric",
    "visualizer",
    "hq",
    "hd",
    "sped",
    "speed",
    "slowed",
    "reverb",
    "nightcore",
    "remaster",
    "remastered",
];

const ROLE_TAG_TAIL: &[&str] = &[
    "remix",
    "rmx",
    "edit",
    "mix",
    "version",
    "cover",
    "bootleg",
    "flip",
    "mashup",
    "instrumental",
    "acoustic",
    "sped",
    "slowed",
    "reverb",
    "nightcore",
    "remaster",
    "remastered",
];

static NOISE_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s*[(\[]([^)\]]*)[)\]]").unwrap());

static NOISE_PHRASE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:free\s+(?:dl|download)|out\s+now|premiere|exclusive|official(?:\s+(?:audio|video|music\s+video|lyric\s+video|visualizer))?|lyrics?(?:\s+video)?|visualizer|hd|hq)$",
    )
    .unwrap()
});

static ROLE_TAG_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\s*[(\[][^)\]]*(?-u:\b)(?:prod\.?|produced\s+by|prod\s+by|feat\.?|featuring|ft\.?|remix|rmx|edit|version|cover|instrumental|original\s+mix|extended\s+mix|radio\s+edit)(?-u:\b)[^)\]]*[)\]]",
    )
    .unwrap()
});

static SPACE_RUN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s{2,}").unwrap());

pub fn looks_like_role_tag(inner: &str) -> bool {
    let lower = inner.trim().to_lowercase();
    let mut words = lower.split_whitespace();
    let Some(first) = words.next() else {
        return false;
    };
    let last = words.last().unwrap_or(first);
    ROLE_TAG_HEAD.contains(&first) || ROLE_TAG_TAIL.contains(&last)
}

fn is_latin_name_char(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch.is_whitespace() || matches!(ch, '-' | '\'' | '`' | '.')
}

pub fn strip_translit_parens(s: &str) -> &str {
    let trimmed = s.trim_end();
    if !trimmed.ends_with(')') {
        return s;
    }
    let Some(open) = trimmed.rfind('(') else {
        return s;
    };
    if open == 0 {
        return s;
    }
    let outer = trimmed[..open].trim_end();
    let inner = &trimmed[open + 1..trimmed.len() - 1];
    if outer.is_empty() || inner.is_empty() || looks_like_role_tag(inner) {
        return s;
    }
    let outer_non_latin = outer.chars().any(|ch| ch as u32 > 0x02af && is_letter(ch));
    let inner_latin_only =
        inner.chars().all(is_latin_name_char) && inner.chars().any(|ch| ch.is_ascii_alphabetic());
    if outer_non_latin && inner_latin_only {
        outer
    } else {
        s
    }
}

fn collapsed(text: &str) -> String {
    SPACE_RUN.replace_all(text, " ").trim().to_string()
}

pub fn strip_noise_tags(title: &str) -> String {
    let replaced = NOISE_TAG.replace_all(title, |caps: &Captures| {
        if NOISE_PHRASE.is_match(caps[1].trim()) {
            String::new()
        } else {
            caps[0].to_string()
        }
    });
    let next = collapsed(&replaced);
    if next.is_empty() {
        title.to_string()
    } else {
        next
    }
}

pub fn strip_role_tags(title: &str) -> String {
    let mut prev = title.to_string();
    for _ in 0..4 {
        let next = collapsed(&ROLE_TAG_PATTERN.replace_all(&prev, ""));
        if next == prev {
            break;
        }
        prev = next;
    }
    if prev.is_empty() {
        title.to_string()
    } else {
        prev
    }
}

#[cfg(test)]
mod tests {
    use super::{looks_like_role_tag, strip_noise_tags, strip_role_tags, strip_translit_parens};

    #[test]
    fn role_tags_are_recognised_by_first_or_last_word() {
        for inner in [
            "cover",
            "Remix",
            "Dj X Remix",
            "feat. Someone",
            "prod. by Y",
            "slowed + reverb",
            "Extended Mix",
            "live at Wembley",
            "nightcore",
            "Remastered",
            "original",
            "with Someone",
            "hd",
        ] {
            assert!(looks_like_role_tag(inner), "{inner:?}");
        }
    }

    #[test]
    fn plain_words_are_not_role_tags() {
        for inner in ["", "   ", "Sasha Fierce", "moxckery", "part 2", "Deluxe"] {
            assert!(!looks_like_role_tag(inner), "{inner:?}");
        }
    }

    #[test]
    fn transcription_in_parens_is_cut() {
        assert_eq!(strip_translit_parens("МОКЕРИ (moxckery)"), "МОКЕРИ");
        assert_eq!(strip_translit_parens("МОКЕРИ (moxckery)  "), "МОКЕРИ");
        assert_eq!(
            strip_translit_parens("Моргенштерн (Morgenshtern)"),
            "Моргенштерн"
        );
        assert_eq!(strip_translit_parens("日本語 (nihongo)"), "日本語");
        assert_eq!(strip_translit_parens("МОКЕРИ (Mo-ke.ri's)"), "МОКЕРИ");
    }

    #[test]
    fn latin_pairs_and_role_tags_stay() {
        for text in [
            "Beyoncé (Sasha Fierce)",
            "трек (cover)",
            "трек (Remix)",
            "трек (feat. Someone)",
            "Track (live)",
            "(only)",
            "no parens",
            "трек ()",
            "трек (123)",
            "трек (Кириллица)",
            "трек (a) tail",
        ] {
            assert_eq!(strip_translit_parens(text), text, "{text:?}");
        }
    }

    #[test]
    fn noise_tags_are_removed() {
        assert_eq!(strip_noise_tags("Song (Official Video)"), "Song");
        assert_eq!(strip_noise_tags("Song [Free Download]"), "Song");
        assert_eq!(strip_noise_tags("Song (Out Now)"), "Song");
        assert_eq!(strip_noise_tags("Song (Lyrics)"), "Song");
        assert_eq!(strip_noise_tags("Song [Lyric Video]"), "Song");
        assert_eq!(strip_noise_tags("Song (HQ) [Premiere]"), "Song");
        assert_eq!(
            strip_noise_tags("Song (Official Music Video) tail"),
            "Song tail"
        );
        assert_eq!(strip_noise_tags("Song (OFFICIAL AUDIO)"), "Song");
        assert_eq!(strip_noise_tags("Song ( hd )"), "Song");
    }

    #[test]
    fn other_tags_are_kept() {
        assert_eq!(strip_noise_tags("Song (Remix)"), "Song (Remix)");
        assert_eq!(strip_noise_tags("Song (feat. X)"), "Song (feat. X)");
        assert_eq!(
            strip_noise_tags("Song (Official Remix)"),
            "Song (Official Remix)"
        );
        assert_eq!(strip_noise_tags("Song (2)"), "Song (2)");
    }

    #[test]
    fn noise_stripping_never_empties_a_title() {
        assert_eq!(strip_noise_tags("(Official Video)"), "(Official Video)");
        assert_eq!(strip_noise_tags("[HD]"), "[HD]");
    }

    #[test]
    fn noise_stripping_collapses_spaces() {
        assert_eq!(strip_noise_tags("A  B (HD)  C"), "A B C");
    }

    #[test]
    fn role_tags_are_removed() {
        assert_eq!(strip_role_tags("Artist (feat. Other)"), "Artist");
        assert_eq!(strip_role_tags("Artist [prod. by Beat]"), "Artist");
        assert_eq!(strip_role_tags("Artist (Radio Edit)"), "Artist");
        assert_eq!(strip_role_tags("Artist (Extended Mix)"), "Artist");
        assert_eq!(strip_role_tags("Artist (Original Mix)"), "Artist");
        assert_eq!(strip_role_tags("Artist (Instrumental)"), "Artist");
        assert_eq!(strip_role_tags("Artist (Cover)"), "Artist");
        assert_eq!(strip_role_tags("Artist (FT. Other)"), "Artist");
    }

    #[test]
    fn role_tags_strip_repeatedly() {
        assert_eq!(strip_role_tags("A (feat. B) [Remix] (Radio Edit)"), "A");
    }

    #[test]
    fn other_brackets_stay_in_role_stripping() {
        assert_eq!(strip_role_tags("Artist (Deluxe)"), "Artist (Deluxe)");
        assert_eq!(strip_role_tags("Artist"), "Artist");
        assert_eq!(strip_role_tags("Aprod (x)"), "Aprod (x)");
    }

    #[test]
    fn role_stripping_never_empties_a_title() {
        assert_eq!(strip_role_tags("(feat. B)"), "(feat. B)");
    }
}
