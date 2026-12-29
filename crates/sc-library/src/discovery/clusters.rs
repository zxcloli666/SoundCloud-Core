use std::collections::{HashMap, HashSet};

use sc_api::{ApiError, Call};
use sc_model::Track;
use serde::Deserialize;
use serde_json::Value;

use crate::discovery::tracks_of;
use crate::fetch::Page;
use crate::keys::ListKey;
use crate::library::Library;
use crate::pages::{Cluster, ClusterId, ClusterNeighbor, PageData};
use crate::plans::Plan;

const SIMILAR_ORDER: [ClusterId; 5] = [
    ClusterId::Wave,
    ClusterId::SameArtist,
    ClusterId::SameVibe,
    ClusterId::FeaturedWith,
    ClusterId::FansAlso,
];
const ARTIST_ORDER: [ClusterId; 5] = [
    ClusterId::Wave,
    ClusterId::Essence,
    ClusterId::Vibe,
    ClusterId::Neighbors,
    ClusterId::Deep,
];

#[derive(Deserialize, Default)]
#[serde(default)]
struct Answer {
    clusters: Vec<Wire>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Wire {
    id: String,
    track_ids: Vec<Value>,
    track_urns: Option<Vec<String>>,
    tracks: Option<Vec<Track>>,
    neighbors: Vec<WireNeighbor>,
    cursor: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct WireNeighbor {
    artist_id: String,
    artist_name: String,
    avatar_url: Option<String>,
    track_id: Value,
}

impl Library {
    pub(super) async fn clusters_page(&self, key: &ListKey, plan: &Plan) -> Result<Page, ApiError> {
        self.clusters_page_with_session(key, plan, true).await
    }

    pub(super) async fn clusters_page_with_session(
        &self,
        key: &ListKey,
        plan: &Plan,
        start: bool,
    ) -> Result<Page, ApiError> {
        let generation = self.generation();
        let call = self.taste_query(Call::get(&plan.path), *key == ListKey::HomeWave);
        let call = if start { call } else { call.query("limit", 28) };
        let answer: Answer = self.0.api.call(call).await?;
        let mut known: Vec<(ClusterId, Wire)> = answer
            .clusters
            .into_iter()
            .filter_map(|wire| Some((ClusterId::from_wire(&wire.id)?, wire)))
            .collect();
        let home = *key == ListKey::HomeWave;
        if home && start && !known.iter().any(|(id, _)| *id == ClusterId::Wave) {
            known.push((ClusterId::Wave, Wire::default()));
        }
        if !known.iter().any(|(id, wire)| {
            *id == ClusterId::Wave
                || !urns_of(wire).is_empty()
                || wire
                    .tracks
                    .as_ref()
                    .is_some_and(|tracks| !tracks.is_empty())
        }) {
            return Ok(Page::of(Vec::new(), None, clusters_doc(Vec::new())));
        }
        let wanted: Vec<String> = known
            .iter()
            .filter(|(_, wire)| wire.tracks.is_none())
            .flat_map(|(_, wire)| urns_of(wire))
            .collect();
        let fetched: HashMap<String, Track> = self
            .0
            .player
            .tracks_by_urns(wanted)
            .await
            .into_iter()
            .map(|track| (track.urn.clone(), track))
            .collect();
        if generation != self.generation() {
            return Err(ApiError::Decode("recommendations changed".into()));
        }
        if home {
            self.wave_anchors();
        }
        let mut clusters = Vec::new();
        let mut loaded = HashSet::new();
        for (id, wire) in known {
            let tracks: Vec<Track> = match wire.tracks {
                Some(tracks) => tracks,
                None => urns_of(&wire)
                    .iter()
                    .filter_map(|urn| fetched.get(urn).cloned())
                    .collect(),
            };
            let tracks = if home && id != ClusterId::Wave {
                self.0.player.wave_picks(tracks, &[], true)
            } else {
                tracks
            };
            if tracks.is_empty() && id != ClusterId::Wave {
                continue;
            }
            for track in &tracks {
                loaded.insert(self.0.entities.put_track(track).urn);
            }
            clusters.push((id, tracks, wire.neighbors, wire.cursor));
        }
        if loaded.is_empty() && !clusters.iter().any(|(id, _, _, _)| *id == ClusterId::Wave) {
            return Err(ApiError::Decode(format!(
                "no tracks could be loaded for {}",
                plan.path
            )));
        }
        let mut shown: Vec<Cluster> = clusters
            .into_iter()
            .map(|(id, tracks, neighbors, cursor)| Cluster {
                id,
                tracks: tracks.iter().map(|track| track.urn.clone()).collect(),
                neighbors: neighbors
                    .into_iter()
                    .filter_map(|neighbor| {
                        let track_urn = urn_of(&neighbor.track_id)?;
                        tracks
                            .iter()
                            .any(|t| t.urn == track_urn)
                            .then_some(ClusterNeighbor {
                                artist_id: neighbor.artist_id,
                                artist_name: neighbor.artist_name,
                                avatar_url: neighbor.avatar_url,
                                track_urn,
                            })
                    })
                    .collect(),
                cursor: cursor.filter(|cursor| !cursor.is_empty()),
            })
            .collect();
        if let Some(order) = order_of(key) {
            shown.retain(|cluster| order.contains(&cluster.id));
            shown.sort_by_key(|cluster| order.iter().position(|id| *id == cluster.id));
        }
        let (wave, cursor) = shown
            .iter()
            .find(|cluster| cluster.id == ClusterId::Wave)
            .or_else(|| {
                shown
                    .iter()
                    .find(|cluster| !home && cluster.neighbors.is_empty())
            })
            .map(|cluster| (cluster.tracks.clone(), cluster.cursor.clone()))
            .unwrap_or_default();
        let tracks: Vec<Track> = wave
            .iter()
            .filter_map(|urn| self.0.entities.track(urn))
            .collect();
        if !start {
            return Ok(Page::of(tracks_of(tracks), None, clusters_doc(shown)));
        }
        let (tracks, cursor) = self.fill_wave(key, tracks, cursor).await;
        let urns: Vec<String> = tracks.iter().map(|track| track.urn.clone()).collect();
        if let Some(cluster) = shown.iter_mut().find(|c| c.id == ClusterId::Wave) {
            cluster.tracks.clone_from(&urns);
            cluster.cursor = (!cursor.is_empty()).then(|| cursor.clone());
        }

        shown.retain(|c| !c.tracks.is_empty());
        Ok(Page::of(tracks_of(tracks), None, clusters_doc(shown)))
    }

    pub(crate) fn taste_query(&self, call: Call, home: bool) -> Call {
        let (languages, genres, hide_listened, hide_liked) = self.0.settings.read(|settings| {
            (
                joined(&settings.soundwave_languages),
                joined(&settings.soundwave_genres),
                settings.soundwave_hide_listened,
                settings.soundwave_hide_liked,
            )
        });
        let mut call = call;
        if home && !languages.is_empty() {
            call = call.query("languages", languages);
        }
        if home && !genres.is_empty() {
            call = call.query("genres", genres);
        }
        call.query("hide_listened", if hide_listened { "1" } else { "0" })
            .query("hide_liked", if hide_liked { "1" } else { "0" })
    }
}

fn clusters_doc(clusters: Vec<Cluster>) -> Option<PageData> {
    Some(PageData::Clusters {
        clusters,
        trouble: None,
    })
}

fn order_of(key: &ListKey) -> Option<&'static [ClusterId]> {
    match key {
        ListKey::SimilarWave { .. } => Some(&SIMILAR_ORDER),
        ListKey::ArtistWave { .. } => Some(&ARTIST_ORDER),
        _ => None,
    }
}

fn joined(values: &[String]) -> String {
    let mut sorted = values.to_vec();
    sorted.sort();
    sorted.join(",")
}

fn urns_of(wire: &Wire) -> Vec<String> {
    match &wire.track_urns {
        Some(urns) => urns.iter().filter(|urn| !urn.is_empty()).cloned().collect(),
        None => wire.track_ids.iter().filter_map(urn_of).collect(),
    }
}

fn urn_of(id: &Value) -> Option<String> {
    let id = match id {
        Value::String(id) => id.clone(),
        Value::Number(id) => id.to_string(),
        _ => return None,
    };
    match id {
        id if id.is_empty() => None,
        id if id.contains(':') => Some(id),
        id => Some(format!("soundcloud:tracks:{id}")),
    }
}
