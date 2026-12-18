use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use sc_i18n::Lang;
use serde_json::{Map, Value};

use crate::catalog::{LocalizedText, NewsKind, NewsStyle, NewsTarget, NewsWindow};
use crate::model::NewsTone;
use crate::rules::{
    BADGE_MAX_CHARS, BANNER_BODY_MAX_CHARS, BODY_MAX_CHARS, NEWS_OS, SUMMARY_MAX_CHARS,
    TITLE_MAX_CHARS, compare_versions, is_accent, is_clean_body, is_clean_text, is_semver,
    parse_lang_key, parse_rfc3339_ms,
};

pub fn parse_window(value: Option<&Value>) -> Option<Option<NewsWindow>> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Some(None);
    };
    let obj = value.as_object()?;
    let from_ms = match obj.get("from").filter(|v| !v.is_null()) {
        None => None,
        Some(v) => Some(parse_rfc3339_ms(v.as_str()?)?),
    };
    let until_ms = match obj.get("until").filter(|v| !v.is_null()) {
        None => None,
        Some(v) => Some(parse_rfc3339_ms(v.as_str()?)?),
    };
    if from_ms.is_none() && until_ms.is_none() {
        return None;
    }
    if let (Some(from), Some(until)) = (from_ms, until_ms)
        && from >= until
    {
        return None;
    }
    Some(Some(NewsWindow { from_ms, until_ms }))
}

pub fn parse_target(value: Option<&Value>) -> Option<NewsTarget> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Some(NewsTarget::default());
    };
    let obj = value.as_object()?;
    let min_app = parse_opt_semver(obj.get("minApp"))?;
    let max_app = parse_opt_semver(obj.get("maxApp"))?;
    if let (Some(min), Some(max)) = (min_app.as_deref(), max_app.as_deref())
        && compare_versions(min, max) == Ordering::Greater
    {
        return None;
    }
    let star = match obj.get("star").filter(|v| !v.is_null()) {
        None => None,
        Some(v) => Some(v.as_bool()?),
    };
    let os = match obj.get("os").filter(|v| !v.is_null()) {
        None => None,
        Some(v) => {
            let list = v.as_array()?;
            if list.is_empty() {
                return None;
            }
            let mut seen = HashSet::new();
            let mut out = Vec::with_capacity(list.len());
            for item in list {
                let name = item.as_str()?;
                if !NEWS_OS.contains(&name) || !seen.insert(name) {
                    return None;
                }
                out.push(name.to_owned());
            }
            Some(out)
        }
    };
    let strict_lang = match obj.get("strictLang").filter(|v| !v.is_null()) {
        None => false,
        Some(v) => v.as_bool()?,
    };
    Some(NewsTarget {
        min_app,
        max_app,
        star,
        os,
        strict_lang,
    })
}

pub fn parse_style(value: Option<&Value>, kind: NewsKind) -> Option<NewsStyle> {
    let mut style = NewsStyle::default();
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Some(style);
    };
    let obj = value.as_object()?;
    if let Some(accent) = obj.get("accent").filter(|v| !v.is_null()) {
        let s = accent.as_str()?;
        if !is_accent(s) {
            return None;
        }
        style.accent = s.to_owned();
    }
    if let Some(tone) = obj.get("tone").filter(|v| !v.is_null()) {
        style.tone = match tone.as_str()? {
            "info" => NewsTone::Info,
            "feature" => NewsTone::Feature,
            "promo" => NewsTone::Promo,
            "warning" => NewsTone::Warning,
            "outage" => NewsTone::Outage,
            _ => return None,
        };
    }
    if let Some(dismissible) = obj.get("dismissible").filter(|v| !v.is_null()) {
        let flag = dismissible.as_bool()?;
        if !flag && kind != NewsKind::Banner {
            return None;
        }
        style.dismissible = flag;
    }
    Some(style)
}

pub fn parse_text(value: &Value, kind: NewsKind) -> Option<HashMap<Lang, LocalizedText>> {
    let obj = value.as_object()?;
    if obj.is_empty() {
        return None;
    }
    let body_max = if kind == NewsKind::Banner {
        BANNER_BODY_MAX_CHARS
    } else {
        BODY_MAX_CHARS
    };
    let need_body = matches!(kind, NewsKind::Chat | NewsKind::Announce);
    let mut out = HashMap::with_capacity(obj.len());
    for (k, v) in obj {
        let Some(lang) = parse_lang_key(k) else {
            continue;
        };
        let entry = v.as_object()?;
        let title = entry.get("title")?.as_str()?;
        if !is_clean_text(title, TITLE_MAX_CHARS) {
            return None;
        }
        let summary = parse_opt_text(entry, "summary", SUMMARY_MAX_CHARS)?;
        let badge = parse_opt_text(entry, "badge", BADGE_MAX_CHARS)?;
        let body = match entry.get("body").filter(|b| !b.is_null()) {
            None => {
                if need_body {
                    return None;
                }
                None
            }
            Some(v) => {
                let s = v.as_str()?;
                if !is_clean_body(s, body_max) {
                    return None;
                }
                Some(s.to_owned())
            }
        };
        out.insert(
            lang,
            LocalizedText {
                title: title.to_owned(),
                summary,
                body,
                badge,
            },
        );
    }
    (!out.is_empty()).then_some(out)
}

fn parse_opt_semver(value: Option<&Value>) -> Option<Option<String>> {
    match value.filter(|v| !v.is_null()) {
        None => Some(None),
        Some(v) => {
            let s = v.as_str()?;
            is_semver(s).then(|| Some(s.to_owned()))
        }
    }
}

fn parse_opt_text(obj: &Map<String, Value>, key: &str, max: usize) -> Option<Option<String>> {
    match obj.get(key).filter(|v| !v.is_null()) {
        None => Some(None),
        Some(v) => {
            let s = v.as_str()?;
            is_clean_text(s, max).then(|| Some(s.to_owned()))
        }
    }
}
