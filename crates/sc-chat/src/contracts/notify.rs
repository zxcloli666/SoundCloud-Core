use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PreviewMode {
    Full,
    NameOnly,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct NotifyPrefs {
    pub enabled: bool,
    pub preview: PreviewMode,
    pub sound: bool,
    #[serde(default)]
    #[serde(alias = "inAppSound")]
    pub in_app_sound: bool,
    #[serde(alias = "streamMode")]
    pub stream_mode: bool,
}

impl Default for NotifyPrefs {
    fn default() -> Self {
        Self {
            enabled: true,
            preview: PreviewMode::Full,
            sound: true,
            in_app_sound: false,
            stream_mode: false,
        }
    }
}
