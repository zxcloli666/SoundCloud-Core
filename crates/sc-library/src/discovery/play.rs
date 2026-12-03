use std::collections::HashSet;

use sc_api::Call;
use sc_model::Track;
use sc_player::{QueueContext, QueueContextKind};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::discovery::session::ClusterFeedback;
use crate::keys::ListKey;
use crate::library::Library;
use crate::pages::{ClusterId, PageData};
use crate::plans::at;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum RandomKind {
    Artist,
    Album,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Picked {
    id: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Listed {
    collection: Vec<Track>,
}

impl Library {
    pub async fn play_artist(&self, artist_id: &str, start: Option<&str>) -> bool {
        let call = Call::get(at("/artists", artist_id, "/tracks"))
            .query("role", "primary")
            .query("sort", "popular")
            .query("limit", "60");
        let fetched = match self.0.api.call::<Listed>(call).await {
            Ok(listed) => listed.collection,
            Err(error) => {
                tracing::debug!(artist_id, "[Library] artist tracks failed: {error}");
                Vec::new()
            }
        };
        let mut queue = Vec::new();
        let mut seen = HashSet::new();
        if let Some(urn) = start {
            let lead = fetched
                .iter()
                .find(|track| track.urn == urn)
                .cloned()
                .or_else(|| self.0.entities.track(urn));
            if let Some(track) = lead.filter(|track| !track.is_locked()) {
                seen.insert(track.urn.clone());
                queue.push(track);
            }
        }
        for track in fetched {
            if !track.is_locked() && seen.insert(track.urn.clone()) {
                queue.push(track);
            }
        }
        let Some(first) = queue.first().cloned() else {
            return false;
        };
        self.0.player.play(first, Some(queue), None);
        true
    }

    pub async fn play_cluster(&self, key: &ListKey, cluster: ClusterId, start: &str) -> bool {
        let (urns, neighbor) = {
            let queries = self.queries();
            let Some(PageData::Clusters { clusters, .. }) =
                queries.map.get(key).and_then(|query| query.page.as_ref())
            else {
                return false;
            };
            let Some(known) = clusters.iter().find(|known| known.id == cluster) else {
                return false;
            };
            let neighbor = known
                .neighbors
                .iter()
                .find(|entry| entry.track_urn == start)
                .map(|entry| entry.artist_id.clone());
            (known.tracks.clone(), neighbor)
        };
        if let Some(artist_id) = neighbor {
            let started = self.play_artist(&artist_id, Some(start)).await;
            if started {
                self.cluster_feedback(cluster, Some(start), ClusterFeedback::Click);
            }
            return started;
        }
        let tracks: Vec<Track> = urns
            .iter()
            .filter_map(|urn| self.0.entities.track(urn))
            .filter(|track| !track.is_locked())
            .collect();
        let Some(first) = tracks.iter().find(|track| track.urn == start).cloned() else {
            return false;
        };
        self.cluster_feedback(cluster, Some(start), ClusterFeedback::Click);
        let context = (cluster == ClusterId::Wave)
            .then(|| wave_context(key))
            .flatten();
        if context.is_some() {
            self.latch_session(key);
        }
        self.0.player.play(first, Some(tracks), context);
        true
    }

    pub async fn play_station(&self, station: ClusterId) -> bool {
        if !self.0.auth.logged_in() {
            return false;
        }
        if station == ClusterId::Wave {
            let started = self.play(&ListKey::HomeWave, None, false).await;
            if started {
                self.pick_station(station);
            }
            return started;
        }
        let has_clusters = self.queries().map.get(&ListKey::HomeWave).is_some_and(|q| {
            q.loaded_at.is_some() && matches!(q.page, Some(PageData::Clusters { .. }))
        });
        if !has_clusters {
            self.open(ListKey::HomeWave);
            let ready = self.first_page(&ListKey::HomeWave).await;
            self.close(&ListKey::HomeWave);
            if !ready {
                return false;
            }
        }
        let first_urn = {
            let queries = self.queries();
            let Some(PageData::Clusters { clusters, .. }) = queries
                .map
                .get(&ListKey::HomeWave)
                .and_then(|query| query.page.as_ref())
            else {
                return false;
            };
            clusters
                .iter()
                .find(|known| known.id == station)
                .and_then(|known| {
                    known
                        .tracks
                        .iter()
                        .find(|urn| {
                            self.0
                                .entities
                                .track(urn)
                                .is_some_and(|track| !track.is_locked())
                        })
                        .cloned()
                })
        };
        let Some(first_urn) = first_urn else {
            return false;
        };
        let started = self
            .play_cluster(&ListKey::HomeWave, station, &first_urn)
            .await;
        if started {
            self.pick_station(station);
        }
        started
    }

    pub async fn play_featured(&self) -> bool {
        let Some(id) = self
            .queries()
            .map
            .get(&ListKey::Featured)
            .and_then(|query| query.items.first().cloned())
        else {
            return false;
        };
        if let Some(track) = self
            .0
            .entities
            .track(&id)
            .filter(|track| !track.is_locked())
        {
            self.0.player.play(track.clone(), Some(vec![track]), None);
            return true;
        }
        if self.0.entities.playlist(&id).is_none() {
            return false;
        }
        let call = Call::get(at("/playlists", &id, "/tracks"));
        let tracks: Vec<Track> = match self.0.api.call::<Listed>(call).await {
            Ok(listed) => listed
                .collection
                .into_iter()
                .filter(|track| !track.is_locked())
                .collect(),
            Err(error) => {
                tracing::warn!("[Library] featured playlist tracks failed: {error}");
                return false;
            }
        };
        let Some(first) = tracks.first().cloned() else {
            return false;
        };
        let context = QueueContext {
            kind: QueueContextKind::Playlist,
            id: Some(id),
        };
        self.0.player.play(first, Some(tracks), Some(context));
        true
    }

    pub async fn random(&self, kind: RandomKind) -> Option<String> {
        let kind = if kind == RandomKind::Artist {
            "artist"
        } else {
            "album"
        };
        let call = Call::get("/discover/random").query("type", kind);
        match self.0.api.call::<Picked>(call).await {
            Ok(picked) => picked.id.filter(|id| !id.is_empty()),
            Err(error) => {
                tracing::debug!("[Library] random pick failed: {error}");
                None
            }
        }
    }
}

pub(crate) fn wave_context(key: &ListKey) -> Option<QueueContext> {
    let (kind, id) = match key {
        ListKey::HomeWave => (QueueContextKind::Wave, None),
        ListKey::SimilarWave { urn } => (QueueContextKind::Similar, Some(urn.clone())),
        ListKey::ArtistWave { id } => (QueueContextKind::ArtistWave, Some(id.clone())),
        _ => return None,
    };
    Some(QueueContext { kind, id })
}
