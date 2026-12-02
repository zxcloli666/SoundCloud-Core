use std::collections::HashSet;

use serde_json::Value;

use crate::catalog::{NewsKind, NewsMediaRef};
use crate::model::NewsMediaRole;
use crate::parse_actions::parse_lang_map;
use crate::rules::{
    ALT_MAX_CHARS, MEDIA_COUNT_ANNOUNCE, MEDIA_COUNT_BANNER, MEDIA_COUNT_CHAT, MEDIA_MAX_BYTES,
    MEDIA_MAX_SIDE, MEDIA_TOTAL_BYTES,
};
use crate::rules_ids::{is_media_path, is_sha256};

pub fn parse_media(value: Option<&Value>, kind: NewsKind) -> Option<Vec<NewsMediaRef>> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Some(Vec::new());
    };
    let list = value.as_array()?;
    let max_files = match kind {
        NewsKind::Banner => MEDIA_COUNT_BANNER,
        NewsKind::Announce => MEDIA_COUNT_ANNOUNCE,
        NewsKind::Chat => MEDIA_COUNT_CHAT,
    };
    if list.len() > max_files {
        return None;
    }
    let mut used = HashSet::new();
    let mut total_bytes = 0usize;
    let mut out = Vec::with_capacity(list.len());
    for entry in list {
        let obj = entry.as_object()?;
        let path = obj.get("path")?.as_str()?;
        if !is_media_path(path) || !used.insert(path) {
            return None;
        }
        let sha256 = obj.get("sha256")?.as_str()?;
        if !is_sha256(sha256) {
            return None;
        }
        let size = usize::try_from(obj.get("size")?.as_u64()?).ok()?;
        if size == 0 || size > MEDIA_MAX_BYTES {
            return None;
        }
        total_bytes = total_bytes.checked_add(size)?;
        if total_bytes > MEDIA_TOTAL_BYTES {
            return None;
        }
        let width = u32::try_from(obj.get("width")?.as_u64()?).ok()?;
        let height = u32::try_from(obj.get("height")?.as_u64()?).ok()?;
        if width == 0 || height == 0 || width > MEDIA_MAX_SIDE || height > MEDIA_MAX_SIDE {
            return None;
        }
        let role = match obj.get("role")?.as_str()? {
            "hero" => NewsMediaRole::Hero,
            "cover" => NewsMediaRole::Cover,
            "inline" => NewsMediaRole::Inline,
            _ => return None,
        };
        let alt = match obj.get("alt").filter(|v| !v.is_null()) {
            None => None,
            Some(v) => Some(parse_lang_map(v, ALT_MAX_CHARS)?),
        };
        out.push(NewsMediaRef {
            path: path.to_owned(),
            sha256: sha256.to_owned(),
            size,
            width,
            height,
            role,
            alt,
        });
    }
    Some(out)
}
