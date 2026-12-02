use std::collections::HashSet;

use serde_json::Value;

use crate::catalog::{NewsIndex, NewsKind, RawNewsItem, RevokedNews};
use crate::parse_actions::parse_actions;
use crate::parse_fields::{parse_style, parse_target, parse_text, parse_window};
use crate::parse_media::parse_media;
use crate::rules::{is_git_rev, is_news_id, is_sha256, parse_rfc3339_ms};

pub fn parse_index(value: &Value) -> Option<NewsIndex> {
    let obj = value.as_object()?;
    if obj.get("schema")?.as_u64()? != 1 {
        return None;
    }
    let rev = obj.get("rev")?.as_str()?;
    if !is_git_rev(rev) {
        return None;
    }
    let generated_ms = parse_rfc3339_ms(obj.get("generated")?.as_str()?)?;
    let revoked = parse_revoked(obj.get("revoked")?)?;
    let raw_items = obj.get("items")?.as_array()?;

    let mut seen_ids = HashSet::new();
    let mut items = Vec::new();
    for entry in raw_items {
        let Some(item) = parse_item(entry) else {
            tracing::warn!("[News] dropping malformed news item from index");
            continue;
        };
        if is_revoked(&revoked, &item.id, &item.hash) {
            continue;
        }
        if seen_ids.insert(item.id.clone()) {
            items.push(item);
        }
    }

    Some(NewsIndex {
        generated_ms,
        rev: rev.to_owned(),
        items,
        revoked,
    })
}

fn parse_revoked(value: &Value) -> Option<Vec<RevokedNews>> {
    let list = value.as_array()?;
    let mut out = Vec::with_capacity(list.len());
    for entry in list {
        let obj = entry.as_object()?;
        let id = obj.get("id")?.as_str()?;
        let hash = obj.get("hash")?.as_str()?;
        if !is_news_id(id) || (hash != "*" && !is_sha256(hash)) {
            return None;
        }
        out.push(RevokedNews {
            id: id.to_owned(),
            hash: hash.to_owned(),
        });
    }
    Some(out)
}

fn is_revoked(revoked: &[RevokedNews], id: &str, hash: &str) -> bool {
    revoked
        .iter()
        .any(|entry| entry.id == id && (entry.hash == "*" || entry.hash == hash))
}

fn parse_item(value: &Value) -> Option<RawNewsItem> {
    let obj = value.as_object()?;
    let id = obj.get("id")?.as_str()?;
    let rev = obj.get("rev")?.as_str()?;
    let hash = obj.get("hash")?.as_str()?;
    if !is_news_id(id) || !is_git_rev(rev) || !is_sha256(hash) {
        return None;
    }
    let kind = match obj.get("kind")?.as_str()? {
        "chat" => NewsKind::Chat,
        "announce" => NewsKind::Announce,
        "banner" => NewsKind::Banner,
        _ => return None,
    };
    let also_in_chat = match obj.get("alsoInChat") {
        None | Some(Value::Null) => matches!(kind, NewsKind::Announce),
        Some(v) => {
            if kind == NewsKind::Chat {
                return None;
            }
            v.as_bool()?
        }
    };
    let published_at_ms = parse_rfc3339_ms(obj.get("publishedAt")?.as_str()?)?;
    let priority = match obj.get("priority") {
        None | Some(Value::Null) => 0u8,
        Some(v) => {
            let n = v.as_u64()?;
            if n > 100 {
                return None;
            }
            n as u8
        }
    };
    let window = parse_window(obj.get("window"))?;
    let target = parse_target(obj.get("target"))?;
    let style = parse_style(obj.get("style"), kind)?;
    let text = parse_text(obj.get("text")?, kind)?;
    let media = parse_media(obj.get("media"), kind)?;
    let actions = parse_actions(obj.get("actions"), kind)?;

    Some(RawNewsItem {
        id: id.to_owned(),
        rev: rev.to_owned(),
        hash: hash.to_owned(),
        kind,
        also_in_chat,
        published_at_ms,
        priority,
        window,
        target,
        style,
        text,
        media,
        actions,
    })
}
