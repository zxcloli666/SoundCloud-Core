use std::fs;
use std::path::Path;

use sc_store::legacy::parse_zustand;
use serde::Deserialize;

use crate::discovery::home::HomeDoc;
use crate::discovery::releases::{KEEP, Seen};
use crate::discovery::search::{SearchDoc, SearchLayout, SearchPrefs, SearchView};
use crate::filters::blocked::{BlockKind, BlockedArtist, Blocklist};
use crate::kinds::SearchMode;
use crate::pages::ClusterId;

const BLOCKED_FILE: &str = "sc-blocked-artists.json";
const HISTORY_FILE: &str = "sc-search-history.json";
const PREFS_FILE: &str = "sc-search-prefs.json";
const SEEN_FILE: &str = "sc-releases-seen.json";
const SETTINGS_FILE: &str = "sc-settings.json";

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct OldSettings {
    home_station: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct OldHistory {
    queries: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct OldPrefs {
    source: Option<String>,
    mode: Option<String>,
    view: Option<SearchView>,
    layout: Option<SearchLayout>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct OldSeen {
    owner: Option<String>,
    urns: Vec<String>,
}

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

pub(crate) fn search(data_dir: &Path) -> Option<SearchDoc> {
    let history = read::<OldHistory>(data_dir, HISTORY_FILE).map(|(_, old)| old.queries);
    let prefs = read::<OldPrefs>(data_dir, PREFS_FILE).map(|(version, old)| prefs_of(version, old));
    if history.is_none() && prefs.is_none() {
        return None;
    }
    tracing::info!("[Library] search history and prefs imported from the old app files");
    Some(SearchDoc {
        history: history.unwrap_or_default(),
        prefs: prefs.unwrap_or_default(),
    })
}

pub(crate) fn releases_seen(data_dir: &Path) -> Option<Seen> {
    let (_, old) = read::<OldSeen>(data_dir, SEEN_FILE)?;
    let mut urns = old.urns;
    urns.truncate(KEEP);
    Some(Seen {
        owner: old.owner,
        urns,
    })
}

pub(crate) fn home(data_dir: &Path) -> Option<HomeDoc> {
    let (_, old) = read::<OldSettings>(data_dir, SETTINGS_FILE)?;
    let station = ClusterId::from_wire(&old.home_station?)?;
    Some(HomeDoc { station })
}

fn prefs_of(version: u32, old: OldPrefs) -> SearchPrefs {
    let mode = match (version, old.source.as_deref(), old.mode.as_deref()) {
        (0, Some("sc"), _) => SearchMode::Soundcloud,
        (_, _, Some("vibe")) => SearchMode::Vibe,
        (1.., _, Some("soundcloud")) => SearchMode::Soundcloud,
        _ => SearchMode::Catalog,
    };
    if version == 0 {
        return SearchPrefs {
            mode,
            ..SearchPrefs::default()
        };
    }
    SearchPrefs {
        mode,
        view: old.view.unwrap_or_default(),
        layout: old.layout.unwrap_or_default(),
    }
}

fn read<T: serde::de::DeserializeOwned>(data_dir: &Path, file: &str) -> Option<(u32, T)> {
    let bytes = fs::read(data_dir.join(file)).ok()?;
    let doc = parse_zustand(&bytes).ok()?;
    let state = serde_json::from_value(doc.state).ok()?;
    Some((doc.version, state))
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

    #[test]
    fn old_search_stores_become_one_search_doc() {
        let dir = tempfile::tempdir().unwrap();
        assert!(search(dir.path()).is_none());
        let history = r#"{"state":{"queries":["lofi","phonk"]},"version":0}"#;
        fs::write(dir.path().join(HISTORY_FILE), history).unwrap();
        let prefs = r#"{"state":{"source":"sc","mode":"text"},"version":0}"#;
        fs::write(dir.path().join(PREFS_FILE), prefs).unwrap();
        let doc = search(dir.path()).unwrap();
        assert_eq!(doc.history, vec!["lofi".to_string(), "phonk".to_string()]);
        assert_eq!(doc.prefs.mode, SearchMode::Soundcloud);
        let prefs = r#"{"state":{"mode":"vibe","view":"moments","layout":"list"},"version":1}"#;
        fs::write(dir.path().join(PREFS_FILE), prefs).unwrap();
        let doc = search(dir.path()).unwrap();
        assert_eq!(
            doc.prefs,
            SearchPrefs {
                mode: SearchMode::Vibe,
                view: SearchView::Moments,
                layout: SearchLayout::List,
            }
        );
    }

    #[test]
    fn the_old_home_station_comes_from_the_old_settings() {
        let dir = tempfile::tempdir().unwrap();
        assert!(home(dir.path()).is_none());
        let old = r#"{"state":{"homeStation":"deep_cuts","volume":40},"version":9}"#;
        fs::write(dir.path().join(SETTINGS_FILE), old).unwrap();
        assert_eq!(home(dir.path()).unwrap().station, ClusterId::DeepCuts);
        let gone = r#"{"state":{"homeStation":"retired"},"version":9}"#;
        fs::write(dir.path().join(SETTINGS_FILE), gone).unwrap();
        assert!(home(dir.path()).is_none());
    }

    #[test]
    fn old_seen_releases_keep_their_owner() {
        let dir = tempfile::tempdir().unwrap();
        let old = r#"{"state":{"owner":"soundcloud:users:7","urns":["soundcloud:tracks:1"]},"version":0}"#;
        fs::write(dir.path().join(SEEN_FILE), old).unwrap();
        let seen = releases_seen(dir.path()).unwrap();
        assert_eq!(seen.owner.as_deref(), Some("soundcloud:users:7"));
        assert_eq!(seen.urns, vec!["soundcloud:tracks:1".to_string()]);
    }
}
