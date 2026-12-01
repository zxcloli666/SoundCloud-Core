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
                assert!(en.contains_key(key), "extra key {key} in {lang}");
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
                let expected = placeholders(&en[key]);
                let actual = placeholders(value);
                assert_eq!(actual, expected, "placeholder mismatch for {key} in {lang}");
            }
        }
    }
}
