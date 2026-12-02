mod table;

use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    En,
    Ru,
    Tr,
    Ko,
    Pt,
    Es,
    Fr,
}

impl Lang {
    pub const ALL: [Lang; 7] = [
        Lang::En,
        Lang::Ru,
        Lang::Tr,
        Lang::Ko,
        Lang::Pt,
        Lang::Es,
        Lang::Fr,
    ];

    pub fn parse(raw: &str) -> Self {
        let code = raw.trim().split(['-', '_']).next().unwrap_or_default();
        match code.to_ascii_lowercase().as_str() {
            "en" => Self::En,
            "ru" => Self::Ru,
            "tr" => Self::Tr,
            "ko" => Self::Ko,
            "pt" => Self::Pt,
            "es" => Self::Es,
            "fr" => Self::Fr,
            _ => Self::En,
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Ru => "ru",
            Self::Tr => "tr",
            Self::Ko => "ko",
            Self::Pt => "pt",
            Self::Es => "es",
            Self::Fr => "fr",
        }
    }
}

impl fmt::Display for Lang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

pub fn plural_suffix(lang: Lang, count: u64) -> &'static str {
    match lang {
        Lang::Ru => {
            let m10 = count % 10;
            let m100 = count % 100;
            if m10 == 1 && m100 != 11 {
                "one"
            } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
                "few"
            } else {
                "many"
            }
        }
        Lang::Ko | Lang::Tr => "other",
        Lang::Fr | Lang::Pt => {
            if count <= 1 {
                "one"
            } else {
                "other"
            }
        }
        Lang::En | Lang::Es => {
            if count == 1 {
                "one"
            } else {
                "other"
            }
        }
    }
}

pub fn text(lang: Lang, key: &str) -> String {
    text_with(lang, key, &[])
}

pub fn text_with(lang: Lang, key: &str, args: &[(&str, &str)]) -> String {
    let Some(template) = table::lookup(lang, key) else {
        table::warn_missing_once(key);
        return key.to_string();
    };
    if args.is_empty() {
        return template.to_string();
    }
    let mut out = template.to_string();
    for &(name, value) in args {
        let needle = format!("{{{name}}}");
        out = out.replace(&needle, value);
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashMap};

    use super::*;

    #[test]
    fn plural_suffix_follows_cldr() {
        assert_eq!(plural_suffix(Lang::Fr, 0), "one");
        assert_eq!(plural_suffix(Lang::Pt, 1), "one");
        assert_eq!(plural_suffix(Lang::Fr, 2), "other");
        assert_eq!(plural_suffix(Lang::En, 0), "other");
        assert_eq!(plural_suffix(Lang::Ru, 22), "few");
        assert_eq!(plural_suffix(Lang::Ko, 1), "other");
    }

    const EXTRA_FORMS: [&str; 4] = ["_zero", "_two", "_few", "_many"];

    fn en_twin(key: &str) -> Option<String> {
        EXTRA_FORMS
            .iter()
            .find_map(|suffix| key.strip_suffix(suffix))
            .map(|stem| format!("{stem}_other"))
    }

    fn placeholders(template: &str) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        let mut rest = template;
        while let Some(start) = rest.find('{') {
            rest = &rest[start + 1..];
            if let Some(end) = rest.find('}') {
                found.insert(rest[..end].to_string());
                rest = &rest[end + 1..];
            } else {
                break;
            }
        }
        found
    }

    #[test]
    fn parses_known_codes_and_falls_back_to_en() {
        assert_eq!(Lang::parse("en"), Lang::En);
        assert_eq!(Lang::parse("ru"), Lang::Ru);
        assert_eq!(Lang::parse("tr"), Lang::Tr);
        assert_eq!(Lang::parse("ko"), Lang::Ko);
        assert_eq!(Lang::parse("pt"), Lang::Pt);
        assert_eq!(Lang::parse("es"), Lang::Es);
        assert_eq!(Lang::parse("fr"), Lang::Fr);
        assert_eq!(Lang::parse("ru-RU"), Lang::Ru);
        assert_eq!(Lang::parse("pt-BR"), Lang::Pt);
        assert_eq!(Lang::parse("KO_kr"), Lang::Ko);
        assert_eq!(Lang::parse("de"), Lang::En);
        assert_eq!(Lang::parse(""), Lang::En);
    }

    #[test]
    fn looks_up_strings_across_namespaces() {
        assert_eq!(text(Lang::En, "chat.new_message"), "New message");
        assert_eq!(text(Lang::Ru, "chat.new_message"), "Новое сообщение");
        assert_eq!(text(Lang::Tr, "tray.play_pause"), "Çal / Duraklat");
        assert_eq!(text(Lang::Fr, "tray.like"), "J'aime");
        assert_eq!(text(Lang::Ru, "discord.paused"), "На паузе");
        assert_eq!(text(Lang::Ko, "obs.now_playing"), "지금 재생 중");
        assert_eq!(
            text(Lang::Ko, "dialog.open_in_browser"),
            "이 링크를 브라우저에서 열까요?"
        );
    }

    #[test]
    fn substitutes_placeholders() {
        assert_eq!(
            text_with(Lang::En, "chat.track", &[("title", "Midnight")]),
            "Track: Midnight"
        );
        assert_eq!(
            text_with(Lang::Ko, "chat.photos", &[("count", "3")]),
            "사진 3장"
        );
        assert_eq!(
            text_with(Lang::Ru, "chat.device_body", &[("device", "MacBook")]),
            "MacBook. Это вы?"
        );
    }

    #[test]
    fn formats_release_plurals_and_news_across_languages() {
        let cases = [
            (Lang::En, 1, "1 new release: A"),
            (Lang::En, 2, "2 new releases: A"),
            (Lang::Ru, 1, "1 новый релиз: A"),
            (Lang::Ru, 2, "2 новых релиза: A"),
            (Lang::Ru, 5, "5 новых релизов: A"),
            (Lang::Fr, 0, "0 nouveauté : A"),
            (Lang::Fr, 1, "1 nouveauté : A"),
            (Lang::Fr, 2, "2 nouveautés : A"),
            (Lang::Ko, 1, "새 릴리스 1개: A"),
            (Lang::Ko, 3, "새 릴리스 3개: A"),
            (Lang::Tr, 1, "1 yeni çıkış: A"),
            (Lang::Tr, 3, "3 yeni çıkış: A"),
            (Lang::Pt, 1, "1 novo lançamento: A"),
            (Lang::Pt, 2, "2 novos lançamentos: A"),
            (Lang::Es, 1, "1 lanzamiento nuevo: A"),
            (Lang::Es, 2, "2 lanzamientos nuevos: A"),
        ];
        for (lang, count, expected) in cases {
            let key = format!(
                "library.releases_notify_body_{}",
                plural_suffix(lang, count)
            );
            let count_str = count.to_string();
            assert_eq!(
                text_with(lang, &key, &[("count", &count_str), ("artists", "A")]),
                expected,
                "{lang:?} {count}"
            );
        }
        assert_eq!(text(Lang::En, "news.close"), "Close");
        assert_eq!(text(Lang::En, "news.channel_title"), "News");
        assert_eq!(text(Lang::Ru, "news.channel_title"), "Новости");
    }

    #[test]
    fn falls_back_to_en_for_missing_language_entry() {
        let mut partial: table::LangMap = HashMap::new();
        partial.insert(
            Lang::En,
            HashMap::from([("dialog.only_en".to_string(), "Fallback text".to_string())]),
        );
        partial.insert(Lang::Pt, HashMap::new());

        assert_eq!(
            table::lookup_in(&partial, Lang::Pt, "dialog.only_en"),
            Some("Fallback text")
        );
        assert_eq!(
            table::lookup_in(&partial, Lang::Fr, "dialog.only_en"),
            Some("Fallback text")
        );
        assert_eq!(table::lookup_in(&partial, Lang::Pt, "dialog.missing"), None);
    }

    #[test]
    fn missing_key_returns_key_itself() {
        assert_eq!(text(Lang::En, "chat.does_not_exist"), "chat.does_not_exist");
        assert_eq!(text(Lang::Ru, "unknown.key"), "unknown.key");
    }

    #[test]
    fn every_en_key_exists_in_every_other_language() {
        let all = table::tables();
        let en = all.get(&Lang::En).expect("en table must exist");
        assert!(!en.is_empty());

        for lang in Lang::ALL {
            if lang == Lang::En {
                continue;
            }
            let map = all.get(&lang).expect("language table must exist");
            for key in en.keys() {
                assert!(map.contains_key(key), "missing key {key} in {lang}");
            }
            for key in map.keys() {
                let known =
                    en.contains_key(key) || en_twin(key).is_some_and(|t| en.contains_key(&t));
                assert!(known, "extra key {key} in {lang}");
            }
        }
    }

    #[test]
    fn placeholders_match_en_across_all_languages() {
        let all = table::tables();
        let en = all.get(&Lang::En).expect("en table must exist");

        for lang in Lang::ALL {
            if lang == Lang::En {
                continue;
            }
            let map = all.get(&lang).expect("language table must exist");
            for (key, value) in map {
                let twin = en_twin(key).unwrap_or_else(|| key.clone());
                let mut expected = placeholders(&en[&twin]);
                let mut actual = placeholders(value);
                if key.ends_with("_one") {
                    expected.remove("count");
                    actual.remove("count");
                }
                assert_eq!(actual, expected, "placeholder mismatch for {key} in {lang}");
            }
        }
    }
}
