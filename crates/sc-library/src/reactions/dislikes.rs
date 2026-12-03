use sc_api::Call;
use sc_player::TasteKind;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::keys::{ListKey, segment};
use crate::library::Library;
use crate::reactions::remote;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct DislikeUndo {
    pub urn: String,
    pub liked: bool,
    pub superliked: bool,
    pub index: Option<usize>,
    pub done: bool,
}

#[derive(Deserialize)]
struct DislikedIds {
    urns: Vec<String>,
}

impl Library {
    pub async fn set_disliked(&self, urn: &str, on: bool) -> bool {
        if !remote(urn) {
            return false;
        }
        self.mark_disliked(urn, on);
        if on {
            self.taste(urn, TasteKind::Dislike);
        }
        self.send_dislike(urn, on).await
    }

    pub async fn dislike(&self, urn: &str) -> DislikeUndo {
        if !remote(urn) {
            return DislikeUndo {
                urn: urn.to_string(),
                liked: false,
                superliked: false,
                index: None,
                done: false,
            };
        }
        let reaction = self.reaction(urn);
        let player = &self.0.player;
        let index = player
            .current()
            .filter(|track| track.urn == urn)
            .and_then(|_| player.queue().index);
        if reaction.liked {
            self.mark_liked(urn, false);
        }
        if index.is_some() {
            player.next();
        }
        let unlike = async {
            if reaction.liked {
                self.send_like(urn, false).await;
            }
        };
        let (_, written) = tokio::join!(unlike, self.set_disliked(urn, true));
        DislikeUndo {
            urn: urn.to_string(),
            liked: reaction.liked,
            superliked: reaction.liked && reaction.superliked,
            index,
            done: written && self.reaction(urn).disliked,
        }
    }

    pub fn undo_dislike(&self, undo: DislikeUndo) {
        self.clear_dislike(&undo.urn);
        let library = self.clone();
        let urn = undo.urn.clone();
        if undo.superliked {
            self.0
                .runtime
                .spawn(async move { library.superlike(&urn, true).await });
        } else if undo.liked {
            self.0
                .runtime
                .spawn(async move { library.like(&urn, true).await });
        }
        let player = &self.0.player;
        let Some(index) = undo.index else {
            return;
        };
        if player.queue().tracks.get(index) == Some(&undo.urn) {
            player.play_index(index);
        }
    }

    pub(crate) fn clear_dislike(&self, urn: &str) {
        if !self.reaction(urn).disliked {
            return;
        }
        self.mark_disliked(urn, false);
        let library = self.clone();
        let urn = urn.to_string();
        self.0
            .runtime
            .spawn(async move { library.send_dislike(&urn, false).await });
    }

    pub(crate) async fn load_dislike_ids_weak(weak: std::sync::Weak<crate::library::Inner>) {
        let api = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            inner.api.clone()
        };
        let ids = match api.call::<DislikedIds>(Call::get("/dislikes/ids")).await {
            Ok(ids) => ids,
            Err(error) => {
                tracing::debug!("[Library] dislike ids failed: {error}");
                return;
            }
        };
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let library = Library(inner);
        {
            let mut marks = library.marks();
            for urn in &ids.urns {
                if !marks.touched.contains(urn) {
                    library.set_flags(&mut marks, urn, |flags| flags.disliked = true);
                }
            }
            marks.dislikes_loaded = true;
        }
        library.push_disliked();
    }

    fn mark_disliked(&self, urn: &str, on: bool) {
        let before = self.flag(urn, |flags| flags.disliked = on);
        if before.disliked != on {
            self.push_disliked();
        }
    }

    async fn send_dislike(&self, urn: &str, on: bool) -> bool {
        let path = format!("/dislikes/{}", segment(urn));
        let call = if on {
            Call::post(path)
        } else {
            Call::delete(path)
        };
        match self.write(call).await {
            Ok(()) => {
                self.invalidate(|key| *key == ListKey::Dislikes);
                true
            }
            Err(error) => {
                tracing::warn!("[Library] dislike write failed, rolling back: {error}");
                self.mark_disliked(urn, !on);
                false
            }
        }
    }
}
