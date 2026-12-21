use std::collections::HashSet;

use sc_library::PlaylistCreate;
use serde::{Deserialize, Serialize};

use crate::config::Timing;
use crate::failure::ImportFailureCode;
use crate::sync_types::{ImportHistoryEntry, ImportSyncEntry, ImportSyncTarget};
use crate::types::{ImportKind, ImportPlaylist, ImportRequest};

pub const HISTORY_LIMIT: usize = 20;
pub const RERUN_TEXT_LIMIT: usize = 200_000;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", default)]
pub struct StoredImport {
    pub history: Vec<StoredHistory>,
    pub sync: Vec<StoredSyncEntry>,
    pub pending: Vec<PendingCreate>,
    pub owned: Vec<OwnedPlaylist>,
    pub adopt: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct StoredHistory {
    #[serde(default)]
    pub owner: String,
    #[serde(flatten)]
    pub entry: ImportHistoryEntry,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct StoredSyncEntry {
    #[serde(default)]
    pub owner: String,
    pub id: String,
    pub title: String,
    pub kind: ImportKind,
    pub request: ImportRequest,
    pub target: ImportSyncTarget,
    #[serde(alias = "baseTitle")]
    pub base_title: String,
    pub enabled: bool,
    #[serde(default)]
    pub seen: Vec<String>,
    #[serde(default)]
    pub added: Vec<String>,
    #[serde(default)]
    pub latest: Vec<String>,
    #[serde(default)]
    pub removed: Vec<String>,
    #[serde(default)]
    #[serde(alias = "lastAt")]
    pub last_at: u64,
    #[serde(default)]
    #[serde(alias = "nextAt")]
    pub next_at: u64,
    #[serde(default)]
    pub fresh: usize,
    #[serde(default)]
    pub error: Option<ImportFailureCode>,
    #[serde(default)]
    pub failures: u32,
}

impl StoredSyncEntry {
    pub fn view(&self) -> ImportSyncEntry {
        ImportSyncEntry {
            id: self.id.clone(),
            title: self.title.clone(),
            kind: self.kind,
            target: self.target.clone(),
            enabled: self.enabled,
            last_at: self.last_at,
            next_at: self.next_at,
            fresh: self.fresh,
            error: self.error,
            failures: self.failures,
            needs_reconnect: self.error == Some(ImportFailureCode::YmTokenInvalid),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct PendingCreate {
    pub owner: String,
    pub title: String,
    #[serde(alias = "queuedAt")]
    pub queued_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(alias = "targetUrn")]
    pub target_urn: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(alias = "goneAt")]
    pub gone_at: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct OwnedPlaylist {
    pub owner: String,
    pub urn: String,
}

pub struct PendingSnapshot {
    pub titles: HashSet<String>,
}

impl StoredImport {
    pub fn history_of(&self, owner: &str) -> Vec<ImportHistoryEntry> {
        self.history
            .iter()
            .filter(|item| item.owner == owner)
            .map(|item| item.entry.clone())
            .collect()
    }

    pub fn sync_views(&self, owner: &str) -> Vec<ImportSyncEntry> {
        self.sync
            .iter()
            .filter(|entry| entry.owner == owner)
            .map(StoredSyncEntry::view)
            .collect()
    }

    pub fn add_history(&mut self, owner: &str, entry: ImportHistoryEntry) {
        self.history.insert(
            0,
            StoredHistory {
                owner: owner.to_string(),
                entry,
            },
        );
        let mut kept = 0;
        self.history.retain(|item| {
            if item.owner != owner {
                return true;
            }
            kept += 1;
            kept <= HISTORY_LIMIT
        });
    }

    pub fn remove_history(&mut self, owner: &str, id: &str) -> bool {
        let before = self.history.len();
        self.history
            .retain(|item| item.owner != owner || item.entry.id != id);
        self.history.len() != before
    }

    pub fn adopt_legacy(&mut self, owner: &str) -> bool {
        if !self.adopt {
            return false;
        }
        self.adopt = false;
        for item in &mut self.history {
            if item.owner.is_empty() {
                item.owner = owner.to_string();
            }
        }
        for entry in &mut self.sync {
            if entry.owner.is_empty() {
                entry.owner = owner.to_string();
            }
        }
        true
    }

    pub fn owned_for(&self, owner: &str) -> HashSet<String> {
        self.owned
            .iter()
            .filter(|entry| entry.owner == owner)
            .map(|entry| entry.urn.clone())
            .collect()
    }

    pub fn remember_owned(&mut self, owner: &str, urns: &[String]) -> bool {
        let mut known = self.owned_for(owner);
        let mut changed = false;
        for urn in urns {
            if known.insert(urn.clone()) {
                self.owned.push(OwnedPlaylist {
                    owner: owner.to_string(),
                    urn: urn.clone(),
                });
                changed = true;
            }
        }
        changed
    }

    pub fn forget_owned(&mut self, owner: &str, urns: &[String]) -> bool {
        let drop: HashSet<&str> = urns.iter().map(String::as_str).collect();
        let before = self.owned.len();
        self.owned
            .retain(|entry| entry.owner != owner || !drop.contains(entry.urn.as_str()));
        self.owned.len() != before
    }

    pub fn remember_pending(
        &mut self,
        owner: &str,
        title: &str,
        target_urn: Option<String>,
        now_ms: u64,
    ) {
        self.pending
            .retain(|entry| entry.owner != owner || entry.title != title);
        self.pending.push(PendingCreate {
            owner: owner.to_string(),
            title: title.to_string(),
            queued_at: now_ms,
            target_urn,
            gone_at: None,
        });
    }

    pub fn reconcile_pending(
        &mut self,
        owner: &str,
        existing: &[ImportPlaylist],
        creates: Option<&[PlaylistCreate]>,
        truncated: bool,
        now_ms: u64,
        timing: &Timing,
    ) -> PendingSnapshot {
        let on_server: HashSet<&str> = creates
            .into_iter()
            .flatten()
            .map(|create| create.target_urn.as_str())
            .collect();
        let ttl_ms = timing.pending_ttl.as_millis() as u64;
        let gone_ms = timing.pending_gone_ttl.as_millis() as u64;
        let mut created_urns = Vec::new();
        let mut kept = Vec::with_capacity(self.pending.len());

        for mut entry in std::mem::take(&mut self.pending) {
            let mine = entry.owner == owner;
            if mine && let Some(found) = existing.iter().find(|pl| pl.title == entry.title) {
                created_urns.push(found.urn.clone());
                continue;
            }
            let server_urn = if mine && creates.is_some() {
                entry.target_urn.as_deref()
            } else {
                None
            };
            if let Some(urn) = server_urn {
                if on_server.contains(urn) {
                    kept.push(entry);
                } else if !truncated {
                    let gone_at = entry.gone_at.unwrap_or(now_ms);
                    if now_ms.saturating_sub(gone_at) < gone_ms {
                        entry.gone_at = Some(gone_at);
                        kept.push(entry);
                    }
                } else if now_ms.saturating_sub(entry.queued_at) < ttl_ms {
                    kept.push(entry);
                }
            } else if now_ms.saturating_sub(entry.queued_at) < ttl_ms {
                kept.push(entry);
            }
        }
        self.pending = kept;
        self.remember_owned(owner, &created_urns);
        let titles = self
            .pending
            .iter()
            .filter(|entry| entry.owner == owner)
            .map(|entry| entry.title.clone())
            .collect();
        PendingSnapshot { titles }
    }
}

pub fn rerunnable(request: &ImportRequest) -> Option<ImportRequest> {
    match request {
        ImportRequest::Text { text } if text.len() <= RERUN_TEXT_LIMIT => Some(request.clone()),
        ImportRequest::Link { url, .. } => Some(ImportRequest::Link {
            url: url.clone(),
            token: None,
        }),
        _ => None,
    }
}
