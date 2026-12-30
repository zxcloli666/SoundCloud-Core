mod table;
#[cfg(test)]
mod tests;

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
    Uk,
    De,
    Ar,
    Zh,
}

impl Lang {
    pub const ALL: [Lang; 11] = [
        Lang::En,
        Lang::Ru,
        Lang::Tr,
        Lang::Ko,
        Lang::Pt,
        Lang::Es,
        Lang::Fr,
        Lang::Uk,
        Lang::De,
        Lang::Ar,
        Lang::Zh,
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
            "uk" => Self::Uk,
            "de" => Self::De,
            "ar" => Self::Ar,
            "zh" => Self::Zh,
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
            Self::Uk => "uk",
            Self::De => "de",
            Self::Ar => "ar",
            Self::Zh => "zh",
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
        Lang::Ru | Lang::Uk => {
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
        Lang::Ar => {
            let m100 = count % 100;
            if count == 0 {
                "zero"
            } else if count == 1 {
                "one"
            } else if count == 2 {
                "two"
            } else if (3..=10).contains(&m100) {
                "few"
            } else if (11..=99).contains(&m100) {
                "many"
            } else {
                "other"
            }
        }
        Lang::Ko | Lang::Tr | Lang::Zh => "other",
        Lang::Fr | Lang::Pt => {
            if count <= 1 {
                "one"
            } else {
                "other"
            }
        }
        Lang::En | Lang::Es | Lang::De => {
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
