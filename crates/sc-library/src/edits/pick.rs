use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

pub fn search_key(text: &str) -> String {
    let lowered = text.to_lowercase().replace('ı', "i");
    let folded: String = lowered.nfkd().filter(|c| !is_combining_mark(*c)).collect();
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn pick_by_title<'a, T>(
    items: &'a [T],
    name: &str,
    title: impl Fn(&T) -> &str,
) -> Option<&'a T> {
    let wanted = search_key(name);
    if wanted.is_empty() {
        return None;
    }
    let terms: Vec<&str> = wanted.split(' ').collect();
    let keys: Vec<String> = items.iter().map(|item| search_key(title(item))).collect();
    let at = keys
        .iter()
        .position(|key| *key == wanted)
        .or_else(|| keys.iter().position(|key| key.starts_with(&wanted)))
        .or_else(|| {
            keys.iter()
                .position(|key| terms.iter().all(|term| key.contains(term)))
        })?;
    items.get(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_playlist_is_found_by_its_exact_name_its_start_then_its_words() {
        let playlists = ["Ночная дорога", "Ночь", "Для машины", "lofi для работы"];
        let pick = |name| pick_by_title(&playlists, name, |title| title).copied();
        assert_eq!(pick("ночь"), Some("Ночь"));
        assert_eq!(pick("Ночн"), Some("Ночная дорога"));
        assert_eq!(pick("работы lofi"), Some("lofi для работы"));
        assert_eq!(pick("тренировка"), None);
        assert_eq!(pick("  "), None);
    }

    #[test]
    fn a_search_key_drops_marks_and_dotless_i() {
        assert_eq!(search_key("  Café   KIRMIZI ı "), "cafe kirmizi i");
    }
}
