use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::keys::word;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ClusterId {
    Wave,
    Essence,
    Vibe,
    Neighbors,
    Deep,
    ForYou,
    TopArtists,
    Adjacent,
    FreshDrops,
    SameVibe,
    DeepCuts,
    SameArtist,
    FeaturedWith,
    FansAlso,
    Discover,
}

impl ClusterId {
    pub(crate) fn from_wire(id: &str) -> Option<Self> {
        let mut camel = String::new();
        let mut upper = false;
        for letter in id.chars() {
            match letter {
                '_' => upper = true,
                _ if upper => {
                    camel.push(letter.to_ascii_uppercase());
                    upper = false;
                }
                _ => camel.push(letter),
            }
        }
        serde_json::from_value(serde_json::Value::String(camel)).ok()
    }

    pub(crate) fn wire(self) -> String {
        word(&self).chars().fold(String::new(), |mut wire, letter| {
            if letter.is_ascii_uppercase() {
                wire.push('_');
            }
            wire.push(letter.to_ascii_lowercase());
            wire
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct Cluster {
    pub id: ClusterId,
    pub tracks: Vec<String>,
    pub neighbors: Vec<ClusterNeighbor>,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct ClusterNeighbor {
    pub artist_id: String,
    pub artist_name: String,
    pub avatar_url: Option<String>,
    pub track_urn: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum WaveTrouble {
    Error,
    AllLiked,
    Building,
    Cold,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GenreShelf {
    pub genre: String,
    pub share: f64,
    pub color: String,
    pub tracks: Vec<String>,
}

pub(crate) type Lines = BTreeMap<String, String>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cluster_ids_go_snake_on_the_wire_and_camel_in_the_app() {
        assert_eq!(ClusterId::from_wire("same_vibe"), Some(ClusterId::SameVibe));
        assert_eq!(ClusterId::from_wire("wave"), Some(ClusterId::Wave));
        assert_eq!(ClusterId::from_wire("mystery"), None);
        assert_eq!(ClusterId::FansAlso.wire(), "fans_also");
        assert_eq!(ClusterId::Deep.wire(), "deep");
    }
}
