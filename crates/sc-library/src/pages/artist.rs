use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case", optional_fields = nullable)]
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
    pub snippet_count: u32,
    #[serde(default)]
    pub album_count: u32,
    #[serde(default)]
    pub related_artists: Vec<RelatedArtist>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ArtistSocial {
    pub kind: String,
    pub url: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub verified: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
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
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case", optional_fields = nullable)]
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
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case", optional_fields = nullable)]
pub struct ArtistAlbum {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub album_id: Option<String>,
    #[serde(default)]
    pub sc_playlist_urn: Option<String>,
    pub title: String,
    #[serde(alias = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub release_year: Option<u32>,
    #[serde(default)]
    pub release_date: Option<String>,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub available_track_count: Option<u32>,
    #[serde(default)]
    pub total_track_count: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case", optional_fields = nullable)]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artist_parses_snippet_count_and_roundtrips_snake_case() {
        let with_snippets: Artist = serde_json::from_str(
            r#"{"id":"11","name":"Kavinsky","track_count":10,"snippet_count":4}"#,
        )
        .unwrap();
        assert_eq!(with_snippets.snippet_count, 4);
        let serialized = serde_json::to_value(&with_snippets).unwrap();
        assert_eq!(serialized["snippet_count"], 4);
        assert!(serialized.get("snippetCount").is_none());
        let roundtrip: Artist = serde_json::from_value(serialized).unwrap();
        assert_eq!(roundtrip, with_snippets);

        let without_snippets: Artist =
            serde_json::from_str(r#"{"id":"11","name":"Kavinsky"}"#).unwrap();
        assert_eq!(without_snippets.snippet_count, 0);
    }

    #[test]
    fn artist_album_roundtrips_kind_after_deserializing_type() {
        let parsed: ArtistAlbum = serde_json::from_str(
            r#"{"id":"al1","title":"OutRun","type":"album","release_year":2013,"cover_url":"https://img/a.jpg","role":"primary"}"#,
        )
        .unwrap();
        let serialized = serde_json::to_value(&parsed).unwrap();
        assert_eq!(serialized["kind"], "album");
        assert_eq!(serialized["release_year"], 2013);
        let roundtrip: ArtistAlbum = serde_json::from_value(serialized).unwrap();
        assert_eq!(roundtrip, parsed);
    }
}
