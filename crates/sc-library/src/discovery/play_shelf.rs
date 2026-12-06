use sc_model::Track;

use crate::keys::ListKey;
use crate::library::Library;
use crate::pages::PageData;

impl Library {
    pub async fn play_album(&self, album_id: &str) -> bool {
        let id = album_id.trim();
        if id.is_empty() {
            return false;
        }
        let key = ListKey::Album { id: id.to_owned() };
        let tracks: Vec<Track> = self
            .rows_of(&key)
            .await
            .into_iter()
            .map(|(_, track)| track)
            .collect();
        let Some(first) = tracks.first().cloned() else {
            return false;
        };
        self.0.player.play(first, Some(tracks), None);
        true
    }

    pub fn play_genre_shelf(&self, genre: &str, start: Option<&str>) -> bool {
        let want = genre.trim().to_lowercase();
        let urns = {
            let queries = self.queries();
            let Some(PageData::Feed { genres }) = queries
                .map
                .get(&ListKey::DiscoverFeed)
                .and_then(|query| query.page.as_ref())
            else {
                return false;
            };
            let Some(shelf) = genres
                .iter()
                .find(|s| s.genre.trim().to_lowercase() == want)
            else {
                return false;
            };
            shelf.tracks.clone()
        };
        self.play_urns(urns, start, crate::discovery::feed::TERRITORY_CAP)
    }

    pub fn play_list_slice(&self, key: &ListKey, start: Option<&str>, limit: usize) -> bool {
        let key = key.clone().normal();
        let urns = self
            .queries()
            .map
            .get(&key)
            .map(|query| query.items.clone())
            .unwrap_or_default();
        self.play_urns(urns, start, limit)
    }

    fn play_urns(&self, urns: Vec<String>, start: Option<&str>, limit: usize) -> bool {
        let tracks: Vec<Track> = urns
            .into_iter()
            .filter_map(|urn| self.0.entities.track(&urn))
            .filter(|track| !track.is_locked())
            .take(limit)
            .collect();
        let first = match start {
            Some(urn) => tracks.iter().find(|track| track.urn == urn).cloned(),
            None => tracks.first().cloned(),
        };
        let Some(first) = first else {
            return false;
        };
        self.0.player.play(first, Some(tracks), None);
        true
    }
}
