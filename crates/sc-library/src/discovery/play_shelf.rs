use sc_model::Track;
use sc_player::{QueueContext, QueueContextKind};

use crate::keys::ListKey;
use crate::library::Library;
use crate::pages::PageData;

impl Library {
    pub async fn play_album(&self, album_id: &str) -> bool {
        let id = album_id.trim();
        if id.is_empty() {
            return false;
        }
        let player = &self.0.player;
        let now = player.now();
        let on_album = now.track.is_some()
            && player.queue().context.is_some_and(|ctx| {
                ctx.kind == QueueContextKind::Album && ctx.id.as_deref() == Some(id)
            });
        if on_album {
            if now.playing {
                player.pause();
            } else {
                player.resume();
            }
            return true;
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
        let context = Some(QueueContext {
            kind: QueueContextKind::Album,
            id: Some(id.to_owned()),
        });
        player.play(first, Some(tracks), context);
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
        self.play_urns(
            &ListKey::DiscoverFeed,
            urns,
            start,
            crate::discovery::feed::TERRITORY_CAP,
        )
    }

    pub fn play_list_slice(&self, key: &ListKey, start: Option<&str>, limit: usize) -> bool {
        let key = key.clone().normal();
        let urns = self
            .queries()
            .map
            .get(&key)
            .map(|query| query.items.clone())
            .unwrap_or_default();
        self.play_urns(&key, urns, start, limit)
    }

    fn play_urns(
        &self,
        key: &ListKey,
        urns: Vec<String>,
        start: Option<&str>,
        limit: usize,
    ) -> bool {
        let keep = self.feed_filter(key);
        let tracks: Vec<Track> = urns
            .into_iter()
            .filter(|urn| {
                keep.as_ref()
                    .is_none_or(|filter| filter.keeps(urn, &self.0.entities))
            })
            .filter_map(|urn| self.0.entities.track(&urn))
            .take(limit)
            .collect();
        let first = match start {
            Some(urn) => tracks.iter().find(|track| track.urn == urn).cloned(),
            None => tracks.first().cloned(),
        };
        let Some(first) = first else {
            return false;
        };
        self.0.player.play_shelf(first, tracks, None);
        true
    }
}
