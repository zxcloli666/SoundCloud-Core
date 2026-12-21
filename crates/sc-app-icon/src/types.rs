use serde::Serialize;
use ts_rs::TS;

pub const STATE_KEY: &str = "app_icon.state";
pub const ROUTE: &str = "app_icon";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum AppIconPersistence {
    #[default]
    Persistent,
    RuntimeOnly,
    SandboxManaged,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct AppIconState {
    pub choice: String,
    pub version: u32,
    pub custom_allowed: bool,
    pub persistence: AppIconPersistence,
    pub presets: Vec<AppIconPreset>,
    pub texts: AppIconTexts,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct AppIconPreset {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct AppIconTexts {
    pub title: String,
    pub desc: String,
    pub dock: String,
    pub sandbox: String,
    pub custom: String,
    pub pick: String,
    pub reset: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconRgba {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}
