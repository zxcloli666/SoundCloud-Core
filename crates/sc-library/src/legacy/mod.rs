use std::fs;
use std::path::Path;

use sc_store::legacy::parse_zustand;
use serde::Deserialize;

use crate::filters::blocked::{BlockKind, BlockedArtist, Blocklist};

const BLOCKED_FILE: &str = "sc-blocked-artists.json";

#[derive(Deserialize)]
struct OldBlocklist {
    #[serde(default)]
    owner: Option<String>,
    #[serde(default)]
    entries: Vec<OldEntry>,
}

#[derive(Deserialize)]
struct OldEntry {
    kind: BlockKind,
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    avatar_url: Option<String>,
    #[serde(default)]
    sc_user_ids: Vec<String>,
    #[serde(default)]
    created_at: Option<String>,
}

pub(crate) fn blocked(data_dir: &Path) -> Option<Blocklist> {
    let bytes = fs::read(data_dir.join(BLOCKED_FILE)).ok()?;
    let doc = parse_zustand(&bytes).ok()?;
    let old: OldBlocklist = serde_json::from_value(doc.state).ok()?;
    let entries: Vec<BlockedArtist> = old
        .entries
        .into_iter()
        .map(|entry| BlockedArtist {
            kind: entry.kind,
            id: entry.id,
            name: entry.name,
            avatar_url: entry.avatar_url,
            sc_user_ids: entry.sc_user_ids,
            created_at: entry.created_at,
        })
        .collect();
    tracing::info!(
        count = entries.len(),
        "[Library] blocked artists imported from the old app files"
    );
    Some(Blocklist {
        owner: old.owner,
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_zustand_blocklist_becomes_the_new_one() {
        let dir = tempfile::tempdir().unwrap();
        let old = r#"{"state":{"owner":"soundcloud:users:1","entries":[
            {"kind":"artist","id":"a1","name":"Main","avatar_url":null,"sc_user_ids":["9"],"created_at":"2026-01-01T00:00:00.000Z"},
            {"kind":"user","id":"7","name":"Uploader","sc_user_ids":[]}
        ]},"version":1}"#;
        fs::write(dir.path().join(BLOCKED_FILE), old).unwrap();
        let list = blocked(dir.path()).unwrap();
        assert_eq!(list.owner.as_deref(), Some("soundcloud:users:1"));
        assert_eq!(list.entries.len(), 2);
        assert_eq!(list.entries[0].kind, BlockKind::Artist);
        assert_eq!(list.entries[0].sc_user_ids, vec!["9".to_string()]);
        assert_eq!(list.entries[1].kind, BlockKind::User);
        assert!(blocked(&dir.path().join("missing")).is_none());
    }
}
