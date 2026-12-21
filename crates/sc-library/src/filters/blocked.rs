use std::path::Path;

use chrono::{DateTime, SecondsFormat};
use sc_api::Call;
use sc_store::{Doc, Error as StoreError, Migrations, Store};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::json;
use ts_rs::TS;

use crate::keys::segment;
use crate::legacy;
use crate::library::{Library, now_ms};

pub const BLOCKED_KEY: &str = "library.blocked";

const DOC_NAME: &str = "blocked";
const DOC_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    User,
    Artist,
}

impl BlockKind {
    fn segment(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Artist => "artist",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct BlockedArtist {
    pub kind: BlockKind,
    pub id: String,
    pub name: String,
    #[serde(alias = "avatarUrl")]
    pub avatar_url: Option<String>,
    #[serde(default)]
    #[serde(alias = "scUserIds")]
    pub sc_user_ids: Vec<String>,
    #[serde(alias = "createdAt")]
    pub created_at: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", default)]
pub(crate) struct Blocklist {
    pub owner: Option<String>,
    pub entries: Vec<BlockedArtist>,
}

#[derive(Deserialize)]
struct Wire {
    kind: BlockKind,
    id: String,
    name: String,
    #[serde(default)]
    avatar_url: Option<String>,
    #[serde(default)]
    sc_user_ids: Vec<String>,
    #[serde(default)]
    created_at: Option<String>,
}

#[derive(Deserialize)]
struct WirePage {
    #[serde(default)]
    collection: Vec<Wire>,
}

impl From<Wire> for BlockedArtist {
    fn from(wire: Wire) -> Self {
        Self {
            kind: wire.kind,
            id: wire.id,
            name: wire.name,
            avatar_url: wire.avatar_url,
            sc_user_ids: wire.sc_user_ids,
            created_at: wire.created_at,
        }
    }
}

pub(crate) fn open(store: &Store, data_dir: &Path) -> Result<Doc<Blocklist>, StoreError> {
    let existed = store.root().join(format!("{DOC_NAME}.json")).exists();
    let doc = store.doc_with::<Blocklist>(DOC_NAME, Migrations::new(DOC_VERSION))?;
    if !existed && let Some(imported) = legacy::blocked(data_dir) {
        doc.set(imported);
    }
    Ok(doc)
}

impl Library {
    pub(crate) async fn load_blocked_weak(
        weak: std::sync::Weak<crate::library::Inner>,
        owner: String,
    ) {
        let api = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let library = Library(inner);
            if library
                .0
                .blocklist
                .read(|list| list.owner.as_deref() != Some(owner.as_str()))
            {
                library.change_blocked(|list| {
                    list.owner = Some(owner.clone());
                    list.entries.clear();
                });
            }
            library.0.api.clone()
        };
        let call = Call::get("/blocked-artists");
        let answer = api.call::<WirePage>(call).await;
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let library = Library(inner);
        match answer {
            Ok(page) if library.me().as_deref() == Some(owner.as_str()) => {
                library.change_blocked(|list| {
                    list.entries = page
                        .collection
                        .into_iter()
                        .map(BlockedArtist::from)
                        .collect();
                })
            }
            Ok(_) => {}
            Err(error) => tracing::debug!("[Library] blocked artists failed: {error}"),
        }
    }

    pub async fn block(&self, entry: BlockedArtist) -> bool {
        let created_at = DateTime::from_timestamp_millis(now_ms() as i64)
            .map(|at| at.to_rfc3339_opts(SecondsFormat::Millis, true));
        let local = BlockedArtist {
            created_at,
            ..entry.clone()
        };
        self.change_blocked(|list| upsert(list, local));
        let path = format!(
            "/blocked-artists/{}/{}",
            entry.kind.segment(),
            segment(&entry.id)
        );
        let body = json!({
            "name": entry.name,
            "avatar_url": entry.avatar_url,
            "sc_user_ids": entry.sc_user_ids,
        });
        match self.0.api.call::<Wire>(Call::put(path).json(&body)).await {
            Ok(saved) => {
                self.change_blocked(|list| upsert(list, saved.into()));
                true
            }
            Err(error) => {
                tracing::warn!("[Library] block failed, rolling back: {error}");
                self.change_blocked(|list| remove(list, entry.kind, &entry.id));
                false
            }
        }
    }

    pub async fn unblock(&self, kind: BlockKind, id: &str) -> bool {
        let previous = self.0.blocklist.read(|list| {
            list.entries
                .iter()
                .find(|entry| entry.kind == kind && entry.id == id)
                .cloned()
        });
        self.change_blocked(|list| remove(list, kind, id));
        let path = format!("/blocked-artists/{}/{}", kind.segment(), segment(id));
        match self.0.api.call::<IgnoredAny>(Call::delete(path)).await {
            Ok(_) => true,
            Err(error) => {
                tracing::warn!("[Library] unblock failed, rolling back: {error}");
                if let Some(previous) = previous {
                    self.change_blocked(|list| upsert(list, previous));
                }
                false
            }
        }
    }

    fn change_blocked(&self, change: impl FnOnce(&mut Blocklist)) {
        let entries = self.0.blocklist.update(|list| {
            change(list);
            list.entries.clone()
        });
        if self.0.blocked.read(|known| *known != entries) {
            self.0.blocked.set(entries);
            self.refilter();
        }
    }
}

fn upsert(list: &mut Blocklist, entry: BlockedArtist) {
    remove(list, entry.kind, &entry.id);
    list.entries.insert(0, entry);
}

fn remove(list: &mut Blocklist, kind: BlockKind, id: &str) {
    list.entries
        .retain(|entry| entry.kind != kind || entry.id != id);
}
