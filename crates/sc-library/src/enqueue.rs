use crate::discovery::filter::genre_matches;
use crate::keys::ListKey;
use crate::library::Library;

impl Library {
    pub async fn queue(&self, key: &ListKey) -> bool {
        self.queue_filtered(key, None).await
    }

    pub async fn queue_filtered(&self, key: &ListKey, genre: Option<&str>) -> bool {
        if self.0.player.current().is_none() {
            return self.play_filtered(key, None, genre, None, false).await;
        }
        let genre_val = genre.map(str::trim).filter(|g| !g.is_empty());
        let tracks: Vec<_> = self
            .rows_of(key)
            .await
            .into_iter()
            .map(|(_, track)| track)
            .filter(|track| {
                genre_val.is_none_or(|want| genre_matches(track.genre.as_deref(), want))
            })
            .collect();
        if tracks.is_empty() {
            return false;
        }
        self.0.player.add_next(tracks);
        true
    }
}
