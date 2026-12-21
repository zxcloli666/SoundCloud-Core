use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const CURRENT_KEY: &str = "palette.current";

pub type Rgb = [u8; 3];
pub type SceneColors = [Rgb; 4];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct CoverPalette {
    pub average: Rgb,
    pub primary: Rgb,
    pub secondary: Rgb,
    pub tint_primary: Rgb,
    pub tint_secondary: Rgb,
    pub accent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ScenePalette {
    pub colors: SceneColors,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct CurrentPalette {
    pub cover_url: Option<String>,
    pub cover: Option<CoverPalette>,
    pub scene_url: Option<String>,
    pub scene: Option<ScenePalette>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct PaletteUrl {
    pub url: String,
}

pub fn art(url: Option<&str>, size: &str) -> Option<String> {
    let url = url?.trim();
    if url.is_empty() {
        return None;
    }
    Some(url.replacen("-large", &format!("-{size}"), 1))
}

pub fn cover_src(artwork_url: Option<&str>) -> Option<String> {
    art(artwork_url, "t200x200")
}
