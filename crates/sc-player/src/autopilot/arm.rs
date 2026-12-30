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
            Some(context) if context.kind == QueueContextKind::Similar && context.id.is_none() => {
                let seed = self.read(|state| state.current_urn().and_then(canonical_track_urn));
                if seed.is_none() {
                    return;
                }
                seed
            }
            _ => None,
        };
        let (shuffle, loaded) = self.change(|state| {
            self.cancel_advance();
            state.queue.context = context.clone();
            state.queue.touch();
            (state.queue.shuffle, state.queue.tracks.len())
        });
        match context {
            Some(context) => self.arm_loaded(&context, similar_seed, shuffle, loaded),
            None => {
                self.set_source(None);
            }
        }
    }

    pub(crate) fn arm_loaded(
        &self,
        context: &QueueContext,
        similar_seed: Option<String>,
        shuffle: bool,
        loaded: usize,
    ) {
        if let Some(seed) = similar_seed {
            self.arm_similar(seed);
        } else {
            self.arm_with(context, shuffle, loaded);
        }
    }

    pub(crate) fn rearm(&self) {
        if self.pilot().source.is_none() {
            return;
        }
        let Some((context, shuffle)) = self.read(|state| {
            state
                .queue
                .context
                .clone()
                .map(|c| (c, state.queue.shuffle))
        }) else {
            return;
        };
        if matches!(
            context.kind,
            QueueContextKind::Likes | QueueContextKind::Playlist | QueueContextKind::Superlikes
        ) {
            self.arm_with(&context, shuffle, 0);
        }
    }

    fn arm_with(&self, context: &QueueContext, shuffle: bool, loaded: usize) {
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
            (QueueContextKind::Superlikes, true, _) => {
                self.arm_all(All::Superlikes);
                return;
            }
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
        let session = self.pilot().session;
        let handle = self.0.runtime.spawn(async move {
            let mut active = source.lock().await;
            let Source::Shuffled { all, buffer, .. } = &mut *active else {
                return;
            };
            if buffer.is_some() || !player.is_source(&source) {
                return;
            }
            match everything(&player, all).await {
                Ok(all) if player.allowed(Action::Control) && player.is_source(&source) => {
                    player.append_candidates(all, Some(&source), session, "");
                    *buffer = Some(Vec::new());
                    player.drop_source(&source);
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::debug!(%error, "[Player] shuffled collection failed, staying lazy");
                }
            }
        });
        self.remember_preload(session, handle.abort_handle());
    }

    fn arm_similar(&self, seed: String) {
        let Some(source) = self.set_source(Some(Source::wave(seed.clone()))) else {
            return;
        };
        let player = self.clone();
        let session = self.pilot().session;
        let handle = self.0.runtime.spawn(async move {
            let mut cursor = source.lock().await;
            match cursor.next(&player).await {
                Ok(first) if player.is_source(&source) => {
                    player.append_candidates(first, Some(&source), session, &seed);
                }
                Ok(_) => {}
                Err(error) => tracing::debug!(%error, "[Player] first similar page failed"),
            }
        });
        self.remember_preload(session, handle.abort_handle());
    }

    fn remember_preload(&self, session: u64, job: tokio::task::AbortHandle) {
        let mut pilot = self.pilot();
        if pilot.session == session {
            pilot.preload = Some(job);
        } else {
            job.abort();
        }
    }
}
