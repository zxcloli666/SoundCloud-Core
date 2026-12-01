use std::collections::HashMap;
use std::fs;
use std::path::Path;

use sc_chat::{ConvId, DeviceId, Millis, UserId};
use sc_store::legacy::parse_zustand;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::backdrop::Hidden;
use crate::devices::Quiet;
use crate::saved;

pub const LEGACY_PREFS: &str = "sc-chat-prefs.json";
const LEGACY_BACKDROP: &str = "sc-chat-backdrop.json";
const LEGACY_DEVICES: &str = "sc-chat-devices.json";
const HOTKEY: &str = "Alt+KeyC";
const DOCK_WIDTH: u32 = 360;
const DOCK_MIN: f64 = 320.0;
const DOCK_MAX: f64 = 480.0;
const TABS_MAX: usize = 4;
pub(crate) const HIDDEN_KEEP_MS: Millis = 7 * 24 * 3_600_000;
pub(crate) const HIDDEN_MAX: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatDock {
    pub hotkey: String,
    pub dock_open: bool,
    pub dock_width: u32,
    pub tabs: Vec<ConvId>,
    pub active: String,
    pub owner: Option<UserId>,
}

impl Default for ChatDock {
    fn default() -> Self {
        Self {
            hotkey: HOTKEY.to_owned(),
            dock_open: false,
            dock_width: DOCK_WIDTH,
            tabs: Vec::new(),
            active: "list".to_owned(),
            owner: None,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct OldPrefs {
    hotkey: Option<String>,
    dock_open: bool,
    dock_width: Option<f64>,
    tabs: Vec<String>,
    active: Option<String>,
    owner: Option<UserId>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct OldBackdrop {
    hidden: HashMap<String, Millis>,
}

pub fn legacy_dock(data_dir: &Path) -> Option<ChatDock> {
    let old: OldPrefs = old_state(data_dir, LEGACY_PREFS)?;
    let tabs: Vec<ConvId> = old
        .tabs
        .iter()
        .filter_map(|tab| tab.parse().ok())
        .take(TABS_MAX)
        .collect();
    let active = old
        .active
        .filter(|active| {
            matches!(active.as_str(), "list" | "room")
                || active
                    .parse::<ConvId>()
                    .is_ok_and(|conv| tabs.contains(&conv))
        })
        .unwrap_or_else(|| "list".to_owned());
    Some(ChatDock {
        hotkey: old
            .hotkey
            .filter(|key| !key.trim().is_empty())
            .unwrap_or_else(|| HOTKEY.to_owned()),
        dock_open: old.dock_open,
        dock_width: old
            .dock_width
            .filter(|width| width.is_finite())
            .map_or(DOCK_WIDTH, |width| {
                width.clamp(DOCK_MIN, DOCK_MAX).round() as u32
            }),
        tabs,
        active,
        owner: old.owner,
    })
}

pub(crate) fn hidden(chat_dir: &Path, data_dir: &Path, now: Millis) -> Hidden {
    once(&chat_dir.join(crate::backdrop::HIDDEN_FILE), || {
        let old: OldBackdrop = old_state(data_dir, LEGACY_BACKDROP)?;
        Some(Hidden {
            hidden: kept(old.hidden, now),
        })
    })
}

pub(crate) fn quiet(chat_dir: &Path, data_dir: &Path, now: Millis) -> HashMap<DeviceId, Millis> {
    let quiet = once(&chat_dir.join(crate::devices::QUIET_FILE), || {
        let old: Quiet = old_state(data_dir, LEGACY_DEVICES)?;
        Some(old)
    });
    quiet
        .quiet
        .into_iter()
        .filter(|(_, until)| *until > now)
        .collect()
}

pub(crate) fn kept(hidden: HashMap<String, Millis>, now: Millis) -> HashMap<String, Millis> {
    let mut fresh: Vec<(String, Millis)> = hidden
        .into_iter()
        .filter(|(_, at)| now - at < HIDDEN_KEEP_MS)
        .collect();
    fresh.sort_by_key(|(_, at)| std::cmp::Reverse(*at));
    fresh.truncate(HIDDEN_MAX);
    fresh.into_iter().collect()
}

fn once<T: Default + Serialize + DeserializeOwned>(
    path: &Path,
    import: impl FnOnce() -> Option<T>,
) -> T {
    if path.exists() {
        return saved::read(path).unwrap_or_default();
    }
    let value = import().unwrap_or_default();
    saved::write(path, &value);
    value
}

fn old_state<T: DeserializeOwned>(data_dir: &Path, file: &str) -> Option<T> {
    let raw = fs::read(data_dir.join(file)).ok()?;
    let doc = parse_zustand(&raw).ok()?;
    serde_json::from_value(doc.state).ok()
}
