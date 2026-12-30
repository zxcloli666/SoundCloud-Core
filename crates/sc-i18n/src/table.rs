use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use crate::Lang;

macro_rules! lang_entry {
    ($lang:expr, $code:literal, $ns:literal) => {
        (
            $lang,
            $ns,
            include_str!(concat!("../locales/", $code, "/", $ns, ".json")),
        )
    };
}

macro_rules! lang_entries {
    ($lang:expr, $code:literal) => {
        [
            lang_entry!($lang, $code, "chat"),
            lang_entry!($lang, $code, "tray"),
            lang_entry!($lang, $code, "dialog"),
            lang_entry!($lang, $code, "netcheck"),
            lang_entry!($lang, $code, "eq"),
            lang_entry!($lang, $code, "discord"),
            lang_entry!($lang, $code, "obs"),
            lang_entry!($lang, $code, "themes"),
            lang_entry!($lang, $code, "link"),
            lang_entry!($lang, $code, "local"),
            lang_entry!($lang, $code, "video"),
            lang_entry!($lang, $code, "pay"),
            lang_entry!($lang, $code, "import"),
            lang_entry!($lang, $code, "app_icon"),
            lang_entry!($lang, $code, "rooms"),
            lang_entry!($lang, $code, "library"),
            lang_entry!($lang, $code, "news"),
            lang_entry!($lang, $code, "update"),
            lang_entry!($lang, $code, "recognize"),
        ]
    };
}

const GROUPS: &[[(Lang, &str, &str); 19]] = &[
    lang_entries!(Lang::En, "en"),
    lang_entries!(Lang::Ru, "ru"),
    lang_entries!(Lang::Tr, "tr"),
    lang_entries!(Lang::Ko, "ko"),
    lang_entries!(Lang::Pt, "pt"),
    lang_entries!(Lang::Es, "es"),
    lang_entries!(Lang::Fr, "fr"),
    lang_entries!(Lang::Uk, "uk"),
    lang_entries!(Lang::De, "de"),
    lang_entries!(Lang::Ar, "ar"),
    lang_entries!(Lang::Zh, "zh"),
];

pub(crate) type LangMap = HashMap<Lang, HashMap<String, String>>;

static TABLES: OnceLock<LangMap> = OnceLock::new();
static WARNED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

pub(crate) fn tables() -> &'static LangMap {
    TABLES.get_or_init(load_all)
}

fn load_all() -> LangMap {
    let mut all: LangMap = HashMap::new();
    for group in GROUPS {
        for &(lang, namespace, raw) in group {
            let entries: HashMap<String, String> =
                serde_json::from_str(raw).expect("embedded locale JSON must be valid");
            let bucket = all.entry(lang).or_default();
            for (key, value) in entries {
                bucket.insert(format!("{namespace}.{key}"), value);
            }
        }
    }
    all
}

pub(crate) fn lookup(lang: Lang, key: &str) -> Option<&'static str> {
    lookup_in(tables(), lang, key)
}

pub(crate) fn lookup_in<'a>(all: &'a LangMap, lang: Lang, key: &str) -> Option<&'a str> {
    if let Some(value) = all.get(&lang).and_then(|m| m.get(key)) {
        return Some(value.as_str());
    }
    if lang != Lang::En
        && let Some(value) = all.get(&Lang::En).and_then(|m| m.get(key))
    {
        return Some(value.as_str());
    }
    None
}

pub(crate) fn warn_missing_once(key: &str) {
    let set = WARNED.get_or_init(|| Mutex::new(HashSet::new()));
    if let Ok(mut guard) = set.lock()
        && guard.insert(key.to_string())
    {
        tracing::warn!(key, "missing i18n key");
    }
}
