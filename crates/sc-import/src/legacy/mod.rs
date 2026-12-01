mod shapes;

use std::fs;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::failure::ImportFailureCode;
use crate::source::ym::clean_token;
use crate::stored::{
    HISTORY_LIMIT, OwnedPlaylist, PendingCreate, StoredHistory, StoredImport, StoredSyncEntry,
};
use crate::stored_session::StoredSession;
use crate::sync_types::{ImportHistoryEntry, ImportSyncSource};
use crate::types::ImportDestination;

use shapes::{
    LegacyHistoryEntry, LegacyOwnedPlaylist, LegacyPendingCreate, LegacyRequest, LegacySession,
    LegacySyncEntry,
};

pub const LEGACY_HISTORY_FILE: &str = "import-history.json";
pub const LEGACY_SESSION_FILE: &str = "import-session.json";
pub const LEGACY_SYNC_FILE: &str = "import_sync.json";
pub const LEGACY_SYNC_ALT_FILE: &str = "import-sync.json";
pub const LEGACY_PENDING_FILE: &str = "ym-import-pending.json";
pub const LEGACY_OWNED_FILE: &str = "ym-import-owned.json";

pub(crate) struct LegacyImport {
    pub stored: StoredImport,
    pub ym_token: Option<String>,
    pub token_file: Option<PathBuf>,
}

fn read_value(path: &Path) -> Option<Value> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn read_entries<T: DeserializeOwned>(value: Value) -> Vec<T> {
    let Value::Array(items) = value else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|item| match serde_json::from_value(item) {
            Ok(entry) => Some(entry),
            Err(error) => {
                tracing::warn!("[Import] skipping a broken legacy entry: {error}");
                None
            }
        })
        .collect()
}

fn history_of(entry: LegacyHistoryEntry) -> StoredHistory {
    StoredHistory {
        owner: String::new(),
        entry: ImportHistoryEntry {
            id: entry.id,
            at: entry.at,
            kind: entry.kind,
            title: entry.title,
            total: entry.total,
            found: entry.found,
            request: entry.request.map(LegacyRequest::into_clean),
            playlist_urn: entry.playlist_urn,
            sync: entry.sync.map(|sync| ImportSyncSource {
                request: sync.request.into_clean(),
                target: sync.target.into(),
            }),
        },
    }
}

fn sync_of(entry: LegacySyncEntry) -> StoredSyncEntry {
    StoredSyncEntry {
        owner: String::new(),
        id: entry.id,
        base_title: if entry.base_title.is_empty() {
            entry.title.clone()
        } else {
            entry.base_title
        },
        title: entry.title,
        kind: entry.kind,
        request: entry.request.into_clean(),
        target: entry.target.into(),
        enabled: entry.enabled,
        seen: entry.seen,
        added: entry.added,
        latest: entry.latest,
        removed: entry.removed,
        last_at: entry.last_at,
        next_at: entry.next_at,
        fresh: entry.fresh,
        error: entry.error.as_deref().map(ImportFailureCode::parse_legacy),
        failures: entry.failures,
    }
}

pub(crate) fn import_main(data_dir: &Path) -> Option<LegacyImport> {
    let mut stored = StoredImport::default();
    let mut ym_token = None;
    let mut token_file = None;
    let mut any = false;

    if let Some(value) = read_value(&data_dir.join(LEGACY_HISTORY_FILE)) {
        any = true;
        stored.history = read_entries::<LegacyHistoryEntry>(value)
            .into_iter()
            .take(HISTORY_LIMIT)
            .map(history_of)
            .collect();
    }

    let sync_path = [LEGACY_SYNC_FILE, LEGACY_SYNC_ALT_FILE]
        .into_iter()
        .map(|name| data_dir.join(name))
        .find_map(|path| read_value(&path).map(|value| (path, value)));
    if let Some((path, mut value)) = sync_path {
        any = true;
        ym_token = value
            .get("ymToken")
            .and_then(Value::as_str)
            .map(clean_token)
            .filter(|token| !token.is_empty());
        if ym_token.is_some() {
            token_file = Some(path);
        }
        let entries = value.get_mut("entries").map(Value::take);
        stored.sync = entries
            .map(read_entries::<LegacySyncEntry>)
            .unwrap_or_default()
            .into_iter()
            .map(sync_of)
            .collect();
    }

    if let Some(value) = read_value(&data_dir.join(LEGACY_PENDING_FILE)) {
        any = true;
        stored.pending = read_entries::<LegacyPendingCreate>(value)
            .into_iter()
            .map(|entry| PendingCreate {
                owner: entry.owner,
                title: entry.title,
                queued_at: entry.queued_at,
                target_urn: entry.target_urn,
                gone_at: entry.gone_at,
            })
            .collect();
    }

    if let Some(value) = read_value(&data_dir.join(LEGACY_OWNED_FILE)) {
        any = true;
        stored.owned = read_entries::<LegacyOwnedPlaylist>(value)
            .into_iter()
            .map(|entry| OwnedPlaylist {
                owner: entry.owner,
                urn: entry.urn,
            })
            .collect();
    }

    stored.adopt = any;
    any.then_some(LegacyImport {
        stored,
        ym_token,
        token_file,
    })
}

fn scrub_tokens(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("ymToken");
            map.remove("token");
            map.values_mut().for_each(scrub_tokens);
        }
        Value::Array(items) => items.iter_mut().for_each(scrub_tokens),
        _ => {}
    }
}

pub(crate) fn remove_token(path: &Path) -> std::io::Result<()> {
    let raw = fs::read_to_string(path)?;
    let mut value: Value = serde_json::from_str(&raw)?;
    scrub_tokens(&mut value);
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    fs::write(&temp, serde_json::to_vec(&value)?)?;
    fs::set_permissions(&temp, fs::metadata(path)?.permissions())?;
    fs::rename(&temp, path)
}

pub(crate) fn import_session(data_dir: &Path) -> Option<StoredSession> {
    let value = read_value(&data_dir.join(LEGACY_SESSION_FILE))?;
    let legacy: LegacySession = serde_json::from_value(value).ok()?;
    if legacy.rows.is_empty() {
        return None;
    }
    Some(StoredSession {
        owner: String::new(),
        kind: legacy.kind,
        title: legacy.title,
        total: legacy.total.max(legacy.rows.len()),
        rows: legacy.rows,
        destination: ImportDestination {
            mode: legacy.destination.mode,
            name: legacy.destination.name,
            playlist_urn: legacy.destination.playlist_urn,
        },
        at: legacy.at,
    })
}
