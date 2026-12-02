use std::cmp::Ordering;
use std::collections::HashMap;

use sc_i18n::Lang;

use crate::catalog::{LocalizedText, RawNewsItem};
use crate::rules::{NEWS_LANGS, compare_versions, normalize_app_version};
use crate::store::NewsDoc;

pub const THIRTY_DAYS_MS: u64 = 30 * 24 * 60 * 60 * 1000;

#[derive(Debug, Clone)]
pub struct TargetContext {
    pub app_version: String,
    pub os: String,
    pub lang: Lang,
    pub logged_in: bool,
    pub premium: bool,
    pub now_unix_ms: u64,
}

pub fn matches_item(item: &RawNewsItem, ctx: &TargetContext) -> bool {
    if let Some(window) = item.window {
        if let Some(from) = window.from_ms
            && ctx.now_unix_ms < from
        {
            return false;
        }
        if let Some(until) = window.until_ms
            && ctx.now_unix_ms >= until
        {
            return false;
        }
    }
    if item.target.min_app.is_some() || item.target.max_app.is_some() {
        let Some(current) = normalize_app_version(&ctx.app_version) else {
            return false;
        };
        if let Some(min) = item.target.min_app.as_deref()
            && compare_versions(current, min) == Ordering::Less
        {
            return false;
        }
        if let Some(max) = item.target.max_app.as_deref()
            && compare_versions(current, max) == Ordering::Greater
        {
            return false;
        }
    }
    if let Some(os_list) = item.target.os.as_deref()
        && !os_list.iter().any(|os| os == &ctx.os)
    {
        return false;
    }
    match item.target.star {
        Some(true) if !(ctx.logged_in && ctx.premium) => return false,
        Some(false) if !(ctx.logged_in && !ctx.premium) => return false,
        _ => {}
    }
    if item.target.strict_lang && !item.text.contains_key(&ctx.lang) {
        return false;
    }
    pick_text(item, ctx.lang).is_some()
}

pub fn is_read(item: &RawNewsItem, doc: &NewsDoc) -> bool {
    if doc.read_ids.iter().any(|id| id == &item.id) {
        return true;
    }
    doc.installed_at
        .is_some_and(|installed| item.published_at_ms < installed.saturating_sub(THIRTY_DAYS_MS))
}

pub fn priority_order(a: &&RawNewsItem, b: &&RawNewsItem) -> Ordering {
    b.priority
        .cmp(&a.priority)
        .then_with(|| b.published_at_ms.cmp(&a.published_at_ms))
        .then_with(|| a.id.cmp(&b.id))
}

pub fn pick_text(item: &RawNewsItem, lang: Lang) -> Option<&LocalizedText> {
    if let Some(exact) = item.text.get(&lang) {
        return Some(exact);
    }
    if item.target.strict_lang {
        return None;
    }
    item.text
        .get(&Lang::En)
        .or_else(|| item.text.get(&Lang::Ru))
        .or_else(|| NEWS_LANGS.iter().find_map(|l| item.text.get(l)))
}

pub fn pick_localized(map: &HashMap<Lang, String>, lang: Lang) -> Option<&str> {
    map.get(&lang)
        .or_else(|| map.get(&Lang::En))
        .or_else(|| map.get(&Lang::Ru))
        .or_else(|| NEWS_LANGS.iter().find_map(|l| map.get(l)))
        .map(String::as_str)
}

pub fn next_window_boundary(items: &[RawNewsItem], now_unix_ms: u64) -> Option<u64> {
    items
        .iter()
        .filter_map(|item| item.window)
        .flat_map(|w| [w.from_ms, w.until_ms])
        .flatten()
        .filter(|&ts| ts > now_unix_ms)
        .min()
}
