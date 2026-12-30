use sc_player::TasteKind;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use sc_api::{ApiError, Call};
use sc_model::Track;

use crate::collection::CollectionSync;
use crate::items::Item;
use crate::keys::{ListKey, segment};
use crate::library::Library;
use crate::plans::{Paging, Plan};
use crate::reactions::remote;

const ALL_PAGE: usize = 200;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LikedTracks {
    pub tracks: Arc<Vec<Track>>,
    pub complete: bool,
    pub confirmed_empty: bool,
}

pub(crate) struct AllLikes {
    owner: String,
    epoch: u64,
    liked: LikedTracks,
}

impl Library {
    pub async fn like(&self, urn: &str, liked: bool) -> bool {
        if !remote(urn) {
            return false;
        }
        self.mark_liked(urn, liked);
        if liked {
            self.taste(urn, TasteKind::Like);
            self.clear_dislike(urn);
        }
        self.send_like(urn, liked).await
    }

    pub(crate) async fn send_like(&self, urn: &str, liked: bool) -> bool {
        let path = format!("/likes/tracks/{}", segment(urn));
        let call = if liked {
            Call::post(path)
        } else {
            Call::delete(path)
        };
        match self.write(call).await {
            Ok(()) => {
                self.liked_written(urn, liked).await;
                self.owned_changed();
                true
            }
            Err(error) => {
                tracing::warn!("[Library] like write failed, rolling back: {error}");
                self.mark_liked(urn, !liked);
                false
            }
        }
    }

    pub(crate) async fn liked_written(&self, urn: &str, liked: bool) {
        let cache = &self.0.cache;
        if liked {
            cache.offline_remember_liked_urn(urn, self.0.entities.track(urn));
        } else {
            cache.offline_forget_liked(urn).await;
        }
        let favoriters = ListKey::Favoriters {
            urn: urn.to_string(),
        };
        self.invalidate(|key| *key == favoriters);
        let track = ListKey::Track {
            urn: urn.to_string(),
        };
        self.later(self.0.timing.recheck, move |library| {
            library.invalidate(|key| *key == track)
        });
    }

    pub(crate) fn mark_liked(&self, urn: &str, liked: bool) {
        let (before, recheck) = {
            let mut marks = self.marks();
            marks.mark_touched(urn.to_string(), tokio::time::Instant::now());
            let before = self.set_flags(&mut marks, urn, |flags| {
                flags.liked = liked;
                if !liked {
                    flags.superliked = false;
                }
            });
            let recheck = liked && marks.dropped.remove(urn);
            if !liked && before.superliked {
                marks.dropped.insert(urn.to_string());
                if let Some(quota) = &mut marks.quota {
                    quota.used = quota.used.saturating_sub(1);
                }
            }
            (before, recheck)
        };
        if before.liked != liked {
            self.shift_my_likes(if liked { 1 } else { -1 });
        }
        self.patch_likes(urn, liked);
        self.drop_all_likes();
        if recheck {
            self.recheck_superlikes();
        }
        self.push_liked();
        self.publish_counts();
    }

    pub(crate) fn patch_likes(&self, urn: &str, liked: bool) {
        let known = liked && self.0.entities.track(urn).is_some();
        self.patch_list(&ListKey::Likes, |query| {
            let at = query.items.iter().position(|item| item == urn);
            match (liked, at) {
                (true, Some(0)) => false,
                (true, at) if known => {
                    if let Some(at) = at {
                        query.items.remove(at);
                    }
                    query.items.insert(0, urn.to_string());
                    true
                }
                (false, Some(at)) => {
                    query.items.remove(at);
                    true
                }
                _ => false,
            }
        });
    }

    pub(crate) fn shift_my_likes(&self, delta: i64) {
        let Some(me) = self.me() else {
            return;
        };
        let add = |count: u32| (i64::from(count) + delta).max(0) as u32;
        self.0.entities.update_user(&me, |profile| {
            let user = &mut profile.user;
            match user.likes_count {
                Some(count) => user.likes_count = Some(add(count)),
                None => {
                    user.public_favorites_count =
                        Some(add(user.public_favorites_count.unwrap_or_default()))
                }
            }
        });
    }

    pub(crate) async fn cached_all_liked(&self) -> Option<LikedTracks> {
        let owner = self.me()?;
        let epoch = self.0.likes_epoch.load(Ordering::SeqCst);
        let cache = self.0.all_likes.lock().await;
        cache
            .as_ref()
            .filter(|known| known.owner == owner && known.epoch == epoch)
            .map(|known| known.liked.clone())
    }

    pub async fn all_liked(&self) -> Result<LikedTracks, ApiError> {
        let Some(owner) = self.me() else {
            return Ok(LikedTracks::default());
        };
        let mut cache = self.0.all_likes.lock().await;
        let epoch = self.0.likes_epoch.load(Ordering::SeqCst);
        if let Some(known) = cache
            .as_ref()
            .filter(|known| known.owner == owner && known.epoch == epoch)
        {
            return Ok(known.liked.clone());
        }
        let plan = Plan {
            paging: Paging::Pages(ALL_PAGE),
            ..ListKey::Likes.plan()
        };
        let mut tracks = Vec::new();
        let mut seen = HashSet::new();
        let mut syncs = Vec::new();
        let mut at = None;
        loop {
            let page = self.page(&ListKey::Likes, &plan, at.as_ref()).await?;
            self.seed(
                &ListKey::Likes,
                crate::query::Load::More,
                std::slice::from_ref(&page),
            );
            let fresh: Vec<Track> = page
                .items
                .into_iter()
                .filter_map(|item| match item {
                    Item::Track(track) => {
                        let stored = self.0.entities.put_track(&track);
                        seen.insert(stored.urn.clone()).then_some(stored)
                    }
                    _ => None,
                })
                .collect();
            self.0.cache.offline_remember_tracks(fresh.clone());
            tracks.extend(fresh);
            syncs.push(page.sync);
            at = page.next;
            if at.is_none() {
                break;
            }
        }
        let (complete, confirmed_empty) = snapshot_of(&syncs);
        let liked = LikedTracks {
            tracks: Arc::new(tracks),
            complete,
            confirmed_empty,
        };
        self.0
            .cache
            .offline_remember_liked(Vec::clone(&liked.tracks), complete, confirmed_empty);
        *cache = complete.then(|| AllLikes {
            owner,
            epoch,
            liked: liked.clone(),
        });
        Ok(liked)
    }

    pub(crate) fn drop_all_likes(&self) {
        self.0.likes_epoch.fetch_add(1, Ordering::SeqCst);
    }
}

pub(crate) fn snapshot_of(syncs: &[Option<CollectionSync>]) -> (bool, bool) {
    let complete = !syncs.is_empty()
        && syncs.iter().all(|sync| {
            sync.as_ref()
                .is_some_and(|sync| sync.last_completed_at.is_some() && !sync.partial())
        });
    let empty = complete
        && syncs
            .iter()
            .all(|sync| sync.as_ref().is_some_and(|sync| sync.status == "ready"));
    (complete, empty)
}
