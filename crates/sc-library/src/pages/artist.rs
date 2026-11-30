use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
#[ts(rename_all = "camelCase", optional_fields = nullable)]
pub struct Artist {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub bio: Option<String>,
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub confidence: f64,
    #[serde(default)]
    pub socials: Vec<ArtistSocial>,
    #[serde(default)]
    pub sc_accounts: Vec<ArtistScAccount>,
    #[serde(default)]
    pub track_count: u32,
    #[serde(default)]
    pub track_count_primary: u32,
    #[serde(default)]
    pub track_count_featured: u32,
    #[serde(default)]
    pub album_count: u32,
    #[serde(default)]
    pub related_artists: Vec<RelatedArtist>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArtistSocial {
    pub kind: String,
    pub url: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub verified: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
#[ts(rename_all = "camelCase")]
pub struct ArtistScAccount {
    pub sc_user_id: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub verified: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
#[ts(rename_all = "camelCase", optional_fields = nullable)]
pub struct RelatedArtist {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub weight: f64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
#[ts(rename_all = "camelCase", optional_fields = nullable)]
pub struct ArtistAlbum {
    pub id: String,
    pub title: String,
    #[serde(rename(serialize = "kind", deserialize = "type"))]
    #[ts(rename = "kind")]
    pub kind: String,
    #[serde(default)]
    pub release_year: Option<u32>,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub role: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
#[ts(rename_all = "camelCase", optional_fields = nullable)]
pub struct ArtistStar {
    #[serde(default)]
    pub premium: bool,
    #[serde(default)]
    pub aura_id: Option<String>,
    #[serde(default)]
    pub custom_hex: Option<String>,
    #[serde(default)]
    pub source_sc_user_id: Option<String>,
}
