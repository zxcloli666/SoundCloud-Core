use std::collections::HashSet;

use sc_model::Track;
use unicode_normalization::UnicodeNormalization;

pub(crate) fn normalize(value: &str) -> String {
    let lower = value.nfkc().collect::<String>().to_lowercase();
    let mut out = String::with_capacity(lower.len());
    let mut gap = false;
    for char in lower.chars() {
        if char.is_alphanumeric() {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(char);
        } else {
            gap = true;
        }
    }
    out
}

pub(crate) fn needles(keywords: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    keywords
        .iter()
        .map(|keyword| normalize(keyword))
        .filter(|keyword| !keyword.is_empty() && seen.insert(keyword.clone()))
        .map(|keyword| format!(" {keyword} "))
        .collect()
}

pub(crate) fn haystack(track: &Track) -> String {
    let enrichment = track.enrichment.as_ref();
    let mut parts: Vec<&str> = vec![track.title.as_str()];
    parts.extend(track.genre.as_deref());
    parts.extend(track.tag_list.as_deref());
    parts.push(track.user.username.as_str());
    if let Some(enrichment) = enrichment {
        parts.extend(
            enrichment
                .primary_artist
                .as_ref()
                .map(|artist| artist.name.as_str()),
        );
        parts.extend(
            enrichment
                .participants
                .iter()
                .flatten()
                .map(|participant| participant.artist.name.as_str()),
        );
    }
    let parts: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    format!(" {} ", normalize(&parts.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keywords_fold_case_width_and_punctuation() {
        assert_eq!(normalize("  Nightcore!!  "), "nightcore");
        assert_eq!(normalize("ＳＰＥＥＤ—up"), "speed up");
        assert_eq!(normalize("Ремикс_2024"), "ремикс 2024");
        assert_eq!(normalize("--"), "");
    }

    #[test]
    fn needles_are_whole_words_without_repeats() {
        assert_eq!(
            needles(&["Sped Up".into(), "sped-up".into(), "".into(), "!!".into()]),
            vec![" sped up ".to_string()]
        );
    }
}
