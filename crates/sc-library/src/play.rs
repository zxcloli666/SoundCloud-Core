use sc_model::Track;
use sc_player::{QueueContext, QueueContextKind};

use crate::keys::ListKey;
use crate::library::Library;

impl Library {
    pub async fn play(&self, key: &ListKey, start: Option<&str>, shuffle: bool) -> bool {
        let mut tracks = self.list_tracks(key);
        if tracks.is_empty() && *key == ListKey::Likes {
            match self.all_liked().await {
                Ok(liked) => tracks = liked.tracks.to_vec(),
                Err(error) => tracing::warn!("[Library] liked tracks failed: {error}"),
            }
        }
        let at = match start {
            Some(urn) => tracks.iter().position(|track| track.urn == urn),
            None if shuffle && !tracks.is_empty() => Some(fastrand::usize(..tracks.len())),
            None => (!tracks.is_empty()).then_some(0),
        };
        let Some(at) = at else {
            return false;
        };
        let player = &self.0.player;
        if shuffle {
            player.set_shuffle(true);
        }
        player.play(tracks[at].clone(), Some(tracks), context_of(key));
        true
    }

    fn list_tracks(&self, key: &ListKey) -> Vec<Track> {
        let items = self
            .queries()
            .map
            .get(key)
            .map(|query| query.items.clone())
            .unwrap_or_default();
        items
            .iter()
            .filter_map(|urn| self.0.entities.track(urn))
            .collect()
    }
}

fn context_of(key: &ListKey) -> Option<QueueContext> {
    let (kind, id) = match key {
        ListKey::Likes => (QueueContextKind::Likes, None),
        ListKey::Superlikes => (QueueContextKind::Superlikes, None),
        ListKey::PlaylistTracks { urn } => (QueueContextKind::Playlist, Some(urn.clone())),
        _ => return None,
    };
    Some(QueueContext { kind, id })
}
