use crate::keys::ListKey;
use crate::library::Library;

impl Library {
    pub async fn queue(&self, key: &ListKey) -> bool {
        if self.0.player.current().is_none() {
            return self.play(key, None, false).await;
        }
        let tracks: Vec<_> = self
            .rows_of(key)
            .await
            .into_iter()
            .map(|(_, track)| track)
            .collect();
        if tracks.is_empty() {
            return false;
        }
        self.0.player.add_next(tracks);
        true
    }
}
