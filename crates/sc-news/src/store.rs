use std::collections::HashSet;
use std::path::Path;

use sc_store::{Doc, Error as StoreError, Migrations, Store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::legacy;

pub const DISCORD_NEWS_ID: &str = "discord-server-2025-04";

const DOC_NAME: &str = "news";
const DOC_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) struct BannerDismissal {
    pub id: String,
    pub hash: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", default)]
pub(crate) struct NewsDoc {
    pub dismissed: Vec<String>,
    #[serde(alias = "bannerDismissed")]
    pub banner_dismissed: Vec<BannerDismissal>,
    #[serde(alias = "seenAnnouncements")]
    pub seen_announcements: Vec<String>,
    #[serde(alias = "readIds")]
    pub read_ids: Vec<String>,
    #[serde(alias = "installedAt")]
    pub installed_at: Option<u64>,
    #[serde(alias = "checkedAt")]
    pub checked_at: Option<u64>,
}

pub(crate) fn open_doc(
    store: &Store,
    data_dir: &Path,
    now_unix_ms: u64,
) -> Result<Doc<NewsDoc>, StoreError> {
    let existed = store.root().join(format!("{DOC_NAME}.json")).exists();
    let migrations = Migrations::new(DOC_VERSION).step(2, migrate_v1_to_v2);
    let doc = store.doc_with::<NewsDoc>(DOC_NAME, migrations)?;
    if !existed {
        if let Some(imported) = legacy::import(data_dir) {
            doc.set(imported);
        } else {
            doc.update(|stored| {
                stored.installed_at = Some(now_unix_ms);
                true
            });
        }
    }
    Ok(doc)
}

fn migrate_v1_to_v2(value: Value) -> Result<Value, String> {
    let raw = value
        .get("dismissed")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut ids = clean_ids(raw);
    push_unique(&mut ids, DISCORD_NEWS_ID);
    Ok(json!({
        "dismissed": ids,
        "banner_dismissed": [],
        "seen_announcements": ids,
        "read_ids": ids,
        "installed_at": null,
        "checked_at": null,
    }))
}

pub(crate) fn clean_ids(values: &[Value]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for value in values {
        if let Some(id) = value.as_str()
            && !id.is_empty()
            && seen.insert(id.to_owned())
        {
            out.push(id.to_owned());
        }
    }
    out
}

pub(crate) fn push_unique(list: &mut Vec<String>, id: &str) -> bool {
    if list.iter().any(|existing| existing == id) {
        return false;
    }
    list.push(id.to_owned());
    true
}

pub(crate) fn mark_read(doc: &Doc<NewsDoc>, ids: &[String]) -> bool {
    doc.update(|stored| {
        let mut changed = false;
        for id in ids {
            if !id.is_empty() && push_unique(&mut stored.read_ids, id) {
                changed = true;
            }
        }
        changed
    })
}

pub(crate) fn mark_seen(doc: &Doc<NewsDoc>, id: &str) -> bool {
    if id.is_empty() {
        return false;
    }
    doc.update(|stored| push_unique(&mut stored.seen_announcements, id))
}

pub(crate) fn dismiss_announce(doc: &Doc<NewsDoc>, id: &str) -> bool {
    if id.is_empty() {
        return false;
    }
    doc.update(|stored| {
        let a = push_unique(&mut stored.dismissed, id);
        let b = push_unique(&mut stored.seen_announcements, id);
        let c = push_unique(&mut stored.read_ids, id);
        a || b || c
    })
}

pub(crate) fn dismiss_banner(doc: &Doc<NewsDoc>, id: &str, hash: &str) -> bool {
    if id.is_empty() || hash.is_empty() {
        return false;
    }
    doc.update(|stored| {
        if let Some(existing) = stored.banner_dismissed.iter_mut().find(|d| d.id == id) {
            if existing.hash == hash {
                return false;
            }
            existing.hash = hash.to_owned();
            return true;
        }
        stored.banner_dismissed.push(BannerDismissal {
            id: id.to_owned(),
            hash: hash.to_owned(),
        });
        true
    })
}

pub(crate) fn set_checked_at(doc: &Doc<NewsDoc>, checked_at: u64) {
    doc.update(|stored| {
        if stored.checked_at == Some(checked_at) {
            return false;
        }
        stored.checked_at = Some(checked_at);
        true
    });
}
