use sc_model::canonical_track_urn;

use crate::autopilot::fetch::{LIKES_PATH, playlist_path};
use crate::autopilot::source::{All, LIKES_PAGE, PLAYLIST_PAGE, Source, everything};
use crate::player::Player;
use crate::types::{Action, QueueContext, QueueContextKind};

impl Player {
    pub fn set_context(&self, context: Option<QueueContext>) {
        if !self.allowed(Action::Control) {
            return;
        }
        let similar_seed = match &context {
            Some(context) if context.kind == QueueContextKind::Similar => {
                let seed = self.read(|state| state.current_urn().and_then(canonical_track_urn));
                if seed.is_none() {
                    return;
                }
                seed
            }
            _ => None,
        };
        self.change(|state| {
            state.queue.context = context.clone();
            state.queue.touch();
        });
        match (context, similar_seed) {
            (_, Some(seed)) => self.arm_similar(seed),
            (Some(context), None) => {
                let loaded = self.read(|state| state.queue.tracks.len());
                self.arm(&context, loaded);
            }
            (None, None) => {
                self.set_source(None);
            }
        }
    }

    pub(crate) fn rearm(&self) {
        if self.pilot().source.is_none() {
            return;
        }
        let Some(context) = self.read(|state| state.queue.context.clone()) else {
            return;
        };
        if matches!(
            context.kind,
            QueueContextKind::Likes | QueueContextKind::Playlist | QueueContextKind::Superlikes
        ) {
            self.arm(&context, 0);
        }
    }

    fn arm(&self, context: &QueueContext, loaded: usize) {
        let shuffle = self.read(|state| state.queue.shuffle);
        let playlist = context.id.clone();
        let source = match (context.kind, shuffle, playlist) {
            (QueueContextKind::Likes, true, _) => {
                self.arm_all(All::Likes);
                return;
            }
            (QueueContextKind::Likes, false, _) => {
                Some(Source::pages(LIKES_PATH.to_owned(), LIKES_PAGE, loaded))
            }
            (QueueContextKind::Playlist, true, Some(urn)) => {
                self.arm_all(All::Playlist(urn));
                return;
            }
            (QueueContextKind::Playlist, false, Some(urn)) => {
                Some(Source::pages(playlist_path(&urn), PLAYLIST_PAGE, loaded))
            }
            (QueueContextKind::Superlikes, true, _) => Some(Source::shuffled(All::Superlikes)),
            (QueueContextKind::Superlikes, false, _) => Some(Source::superlikes(loaded)),
            _ => None,
        };
        self.set_source(source);
    }

    fn arm_all(&self, collection: All) {
        let Some(source) = self.set_source(Some(Source::shuffled(collection))) else {
            return;
        };
        let player = self.clone();
        self.0.runtime.spawn(async move {
            let mut active = source.lock().await;
            let Source::Shuffled { all, buffer, .. } = &mut *active else {
                return;
            };
            if buffer.is_some() || !player.is_source(&source) {
                return;
            }
            match everything(&player, all).await {
                Ok(all) if player.is_source(&source) => {
                    let rest = player.unqueued(all);
                    *buffer = Some(Vec::new());
                    if player.allowed(Action::Control) {
                        let tracks = rest.into_iter().map(std::sync::Arc::new).collect();
                        player.change(|state| {
                            if player.is_source(&source) {
                                state.queue.add(tracks, None);
                                player.drop_source(&source);
                            }
                        });
                    }
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::debug!(%error, "[Player] shuffled collection failed, staying lazy");
                }
            }
        });
    }

    fn arm_similar(&self, seed: String) {
        let Some(source) = self.set_source(Some(Source::wave(seed))) else {
            return;
        };
        let player = self.clone();
        self.0.runtime.spawn(async move {
            match player.next_page(&source).await {
                Ok(first) if player.is_source(&source) => {
                    let fresh = player.unqueued(first);
                    player.add(fresh, None);
                }
                Ok(_) => {}
                Err(error) => tracing::debug!(%error, "[Player] first similar page failed"),
            }
        });
    }
}
