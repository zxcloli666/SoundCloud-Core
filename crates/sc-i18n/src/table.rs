use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use crate::Lang;

const RAW: &[(Lang, &str, &str)] = &[
    (Lang::En, "chat", include_str!("../locales/en/chat.json")),
    (Lang::En, "tray", include_str!("../locales/en/tray.json")),
    (
        Lang::En,
        "dialog",
        include_str!("../locales/en/dialog.json"),
    ),
    (
        Lang::En,
        "netcheck",
        include_str!("../locales/en/netcheck.json"),
    ),
    (Lang::En, "eq", include_str!("../locales/en/eq.json")),
    (
        Lang::En,
        "discord",
        include_str!("../locales/en/discord.json"),
    ),
    (Lang::En, "obs", include_str!("../locales/en/obs.json")),
    (
        Lang::En,
        "themes",
        include_str!("../locales/en/themes.json"),
    ),
    (Lang::En, "link", include_str!("../locales/en/link.json")),
    (Lang::En, "local", include_str!("../locales/en/local.json")),
    (Lang::En, "video", include_str!("../locales/en/video.json")),
    (Lang::En, "pay", include_str!("../locales/en/pay.json")),
    (
        Lang::En,
        "import",
        include_str!("../locales/en/import.json"),
    ),
    (
        Lang::En,
        "app_icon",
        include_str!("../locales/en/app_icon.json"),
    ),
    (Lang::En, "rooms", include_str!("../locales/en/rooms.json")),
    (
        Lang::En,
        "library",
        include_str!("../locales/en/library.json"),
    ),
    (Lang::En, "news", include_str!("../locales/en/news.json")),
    (Lang::Ru, "chat", include_str!("../locales/ru/chat.json")),
    (Lang::Ru, "tray", include_str!("../locales/ru/tray.json")),
    (
        Lang::Ru,
        "dialog",
        include_str!("../locales/ru/dialog.json"),
    ),
    (
        Lang::Ru,
        "netcheck",
        include_str!("../locales/ru/netcheck.json"),
    ),
    (Lang::Ru, "eq", include_str!("../locales/ru/eq.json")),
    (
        Lang::Ru,
        "discord",
        include_str!("../locales/ru/discord.json"),
    ),
    (Lang::Ru, "obs", include_str!("../locales/ru/obs.json")),
    (
        Lang::Ru,
        "themes",
        include_str!("../locales/ru/themes.json"),
    ),
    (Lang::Ru, "link", include_str!("../locales/ru/link.json")),
    (Lang::Ru, "local", include_str!("../locales/ru/local.json")),
    (Lang::Ru, "video", include_str!("../locales/ru/video.json")),
    (Lang::Ru, "pay", include_str!("../locales/ru/pay.json")),
    (
        Lang::Ru,
        "import",
        include_str!("../locales/ru/import.json"),
    ),
    (
        Lang::Ru,
        "app_icon",
        include_str!("../locales/ru/app_icon.json"),
    ),
    (Lang::Ru, "rooms", include_str!("../locales/ru/rooms.json")),
    (
        Lang::Ru,
        "library",
        include_str!("../locales/ru/library.json"),
    ),
    (Lang::Ru, "news", include_str!("../locales/ru/news.json")),
    (Lang::Tr, "chat", include_str!("../locales/tr/chat.json")),
    (Lang::Tr, "tray", include_str!("../locales/tr/tray.json")),
    (
        Lang::Tr,
        "dialog",
        include_str!("../locales/tr/dialog.json"),
    ),
    (
        Lang::Tr,
        "netcheck",
        include_str!("../locales/tr/netcheck.json"),
    ),
    (Lang::Tr, "eq", include_str!("../locales/tr/eq.json")),
    (
        Lang::Tr,
        "discord",
        include_str!("../locales/tr/discord.json"),
    ),
    (Lang::Tr, "obs", include_str!("../locales/tr/obs.json")),
    (
        Lang::Tr,
        "themes",
        include_str!("../locales/tr/themes.json"),
    ),
    (Lang::Tr, "link", include_str!("../locales/tr/link.json")),
    (Lang::Tr, "local", include_str!("../locales/tr/local.json")),
    (Lang::Tr, "video", include_str!("../locales/tr/video.json")),
    (Lang::Tr, "pay", include_str!("../locales/tr/pay.json")),
    (
        Lang::Tr,
        "import",
        include_str!("../locales/tr/import.json"),
    ),
    (
        Lang::Tr,
        "app_icon",
        include_str!("../locales/tr/app_icon.json"),
    ),
    (Lang::Tr, "rooms", include_str!("../locales/tr/rooms.json")),
    (
        Lang::Tr,
        "library",
        include_str!("../locales/tr/library.json"),
    ),
    (Lang::Tr, "news", include_str!("../locales/tr/news.json")),
    (Lang::Ko, "chat", include_str!("../locales/ko/chat.json")),
    (Lang::Ko, "tray", include_str!("../locales/ko/tray.json")),
    (
        Lang::Ko,
        "dialog",
        include_str!("../locales/ko/dialog.json"),
    ),
    (
        Lang::Ko,
        "netcheck",
        include_str!("../locales/ko/netcheck.json"),
    ),
    (Lang::Ko, "eq", include_str!("../locales/ko/eq.json")),
    (
        Lang::Ko,
        "discord",
        include_str!("../locales/ko/discord.json"),
    ),
    (Lang::Ko, "obs", include_str!("../locales/ko/obs.json")),
    (
        Lang::Ko,
        "themes",
        include_str!("../locales/ko/themes.json"),
    ),
    (Lang::Ko, "link", include_str!("../locales/ko/link.json")),
    (Lang::Ko, "local", include_str!("../locales/ko/local.json")),
    (Lang::Ko, "video", include_str!("../locales/ko/video.json")),
    (Lang::Ko, "pay", include_str!("../locales/ko/pay.json")),
    (
        Lang::Ko,
        "import",
        include_str!("../locales/ko/import.json"),
    ),
    (
        Lang::Ko,
        "app_icon",
        include_str!("../locales/ko/app_icon.json"),
    ),
    (Lang::Ko, "rooms", include_str!("../locales/ko/rooms.json")),
    (
        Lang::Ko,
        "library",
        include_str!("../locales/ko/library.json"),
    ),
    (Lang::Ko, "news", include_str!("../locales/ko/news.json")),
    (Lang::Pt, "chat", include_str!("../locales/pt/chat.json")),
    (Lang::Pt, "tray", include_str!("../locales/pt/tray.json")),
    (
        Lang::Pt,
        "dialog",
        include_str!("../locales/pt/dialog.json"),
    ),
    (
        Lang::Pt,
        "netcheck",
        include_str!("../locales/pt/netcheck.json"),
    ),
    (Lang::Pt, "eq", include_str!("../locales/pt/eq.json")),
    (
        Lang::Pt,
        "discord",
        include_str!("../locales/pt/discord.json"),
    ),
    (Lang::Pt, "obs", include_str!("../locales/pt/obs.json")),
    (
        Lang::Pt,
        "themes",
        include_str!("../locales/pt/themes.json"),
    ),
    (Lang::Pt, "link", include_str!("../locales/pt/link.json")),
    (Lang::Pt, "local", include_str!("../locales/pt/local.json")),
    (Lang::Pt, "video", include_str!("../locales/pt/video.json")),
    (Lang::Pt, "pay", include_str!("../locales/pt/pay.json")),
    (
        Lang::Pt,
        "import",
        include_str!("../locales/pt/import.json"),
    ),
    (
        Lang::Pt,
        "app_icon",
        include_str!("../locales/pt/app_icon.json"),
    ),
    (Lang::Pt, "rooms", include_str!("../locales/pt/rooms.json")),
    (
        Lang::Pt,
        "library",
        include_str!("../locales/pt/library.json"),
    ),
    (Lang::Pt, "news", include_str!("../locales/pt/news.json")),
    (Lang::Es, "chat", include_str!("../locales/es/chat.json")),
    (Lang::Es, "tray", include_str!("../locales/es/tray.json")),
    (
        Lang::Es,
        "dialog",
        include_str!("../locales/es/dialog.json"),
    ),
    (
        Lang::Es,
        "netcheck",
        include_str!("../locales/es/netcheck.json"),
    ),
    (Lang::Es, "eq", include_str!("../locales/es/eq.json")),
    (
        Lang::Es,
        "discord",
        include_str!("../locales/es/discord.json"),
    ),
    (Lang::Es, "obs", include_str!("../locales/es/obs.json")),
    (
        Lang::Es,
        "themes",
        include_str!("../locales/es/themes.json"),
    ),
    (Lang::Es, "link", include_str!("../locales/es/link.json")),
    (Lang::Es, "local", include_str!("../locales/es/local.json")),
    (Lang::Es, "video", include_str!("../locales/es/video.json")),
    (Lang::Es, "pay", include_str!("../locales/es/pay.json")),
    (
        Lang::Es,
        "import",
        include_str!("../locales/es/import.json"),
    ),
    (
        Lang::Es,
        "app_icon",
        include_str!("../locales/es/app_icon.json"),
    ),
    (Lang::Es, "rooms", include_str!("../locales/es/rooms.json")),
    (
        Lang::Es,
        "library",
        include_str!("../locales/es/library.json"),
    ),
    (Lang::Es, "news", include_str!("../locales/es/news.json")),
    (Lang::Fr, "chat", include_str!("../locales/fr/chat.json")),
    (Lang::Fr, "tray", include_str!("../locales/fr/tray.json")),
    (
        Lang::Fr,
        "dialog",
        include_str!("../locales/fr/dialog.json"),
    ),
    (
        Lang::Fr,
        "netcheck",
        include_str!("../locales/fr/netcheck.json"),
    ),
    (Lang::Fr, "eq", include_str!("../locales/fr/eq.json")),
    (
        Lang::Fr,
        "discord",
        include_str!("../locales/fr/discord.json"),
    ),
    (Lang::Fr, "obs", include_str!("../locales/fr/obs.json")),
    (
        Lang::Fr,
        "themes",
        include_str!("../locales/fr/themes.json"),
    ),
    (Lang::Fr, "link", include_str!("../locales/fr/link.json")),
    (Lang::Fr, "local", include_str!("../locales/fr/local.json")),
    (Lang::Fr, "video", include_str!("../locales/fr/video.json")),
    (Lang::Fr, "pay", include_str!("../locales/fr/pay.json")),
    (
        Lang::Fr,
        "import",
        include_str!("../locales/fr/import.json"),
    ),
    (
        Lang::Fr,
        "app_icon",
        include_str!("../locales/fr/app_icon.json"),
    ),
    (Lang::Fr, "rooms", include_str!("../locales/fr/rooms.json")),
    (
        Lang::Fr,
        "library",
        include_str!("../locales/fr/library.json"),
    ),
    (Lang::Fr, "news", include_str!("../locales/fr/news.json")),
];

pub(crate) type LangMap = HashMap<Lang, HashMap<String, String>>;

static TABLES: OnceLock<LangMap> = OnceLock::new();
static WARNED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

pub(crate) fn tables() -> &'static LangMap {
    TABLES.get_or_init(load_all)
}

fn load_all() -> LangMap {
    let mut all: LangMap = HashMap::new();
    for &(lang, namespace, raw) in RAW {
        let entries: HashMap<String, String> =
            serde_json::from_str(raw).expect("embedded locale JSON must be valid");
        let bucket = all.entry(lang).or_default();
        for (key, value) in entries {
            bucket.insert(format!("{namespace}.{key}"), value);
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
