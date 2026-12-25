use std::time::Duration;

use sc_api::Call;
use tokio::time::Instant;

use crate::LibraryNotice;
use crate::keys::{ListKey, segment};
use crate::library::Library;
use crate::reactions::{SuperlikeQuota, remote};

const LIMIT_REACHED: &str = "superlike_limit_reached";
const QUOTA_FRESH: Duration = Duration::from_secs(60);

impl Library {
    pub async fn superlike(&self, urn: &str, on: bool) -> bool {
        if !remote(urn) {
            return false;
        }
        if on {
            self.taste(urn, sc_player::TasteKind::Superlike);
        }
        if !on {
            return self.remove_superlike(urn).await;
        }
        if self.marks().quota.is_some_and(|quota| quota.full()) {
            self.0.notice.emit(&LibraryNotice::SuperlikeLimit {
                urn: urn.to_string(),
            });
            return false;
        }
        self.add_superlike(urn).await
    }

    pub async fn move_superlike(&self, from: &str, to: &str) -> bool {
        self.remove_superlike(from).await && self.add_superlike(to).await
    }

    pub(crate) async fn load_quota_weak(weak: std::sync::Weak<crate::library::Inner>, force: bool) {
        let api = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let library = Library(inner);
            let premium = library.0.auth.premium();
            let fresh = library
                .marks()
                .quota_at
                .is_some_and(|(at, was)| was == premium && at.elapsed() < QUOTA_FRESH);
            if fresh && !force {
                return;
            }
            library.0.api.clone()
        };
        let answer = api
            .call::<SuperlikeQuota>(Call::get("/superlikes/quota"))
            .await;
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let library = Library(inner);
        match answer {
            Ok(quota) => library.remember_quota(quota),
            Err(error) => tracing::debug!("[Library] superlike quota failed: {error}"),
        }
    }

    pub(crate) async fn load_quota(&self, force: bool) {
        let premium = self.0.auth.premium();
        let fresh = self
            .marks()
            .quota_at
            .is_some_and(|(at, was)| was == premium && at.elapsed() < QUOTA_FRESH);
        if fresh && !force {
            return;
        }
        match self
            .0
            .api
            .call::<SuperlikeQuota>(Call::get("/superlikes/quota"))
            .await
        {
            Ok(quota) => self.remember_quota(quota),
            Err(error) => tracing::debug!("[Library] superlike quota failed: {error}"),
        }
    }

    pub(crate) fn recheck_superlikes(&self) {
        self.invalidate(|key| *key == ListKey::Superlikes);
        let weak = self.weak();
        self.0
            .runtime
            .spawn(async move { Library::load_quota_weak(weak, true).await });
    }

    async fn add_superlike(&self, urn: &str) -> bool {
        let liked = self.reaction(urn).liked;
        self.mark_superliked(urn, true, !liked, true);
        if !liked {
            self.clear_dislike(urn);
        }
        let call = Call::post(format!("/superlikes/{}", segment(urn))).silent(&[402]);
        let answer = self.0.api.call::<SuperlikeQuota>(call).await;
        self.marks().writing.remove(urn);
        match answer {
            Ok(quota) => {
                self.remember_quota(quota);
                if !liked {
                    self.liked_written(urn, true).await;
                }
                self.invalidate(|key| *key == ListKey::Superlikes);
                self.owned_changed();
                true
            }
            Err(error) => {
                tracing::warn!("[Library] superlike failed, rolling back: {error}");
                self.mark_superliked(urn, false, !liked, false);
                if error.code().as_deref() == Some(LIMIT_REACHED) {
                    self.recheck_superlikes();
                    self.0.notice.emit(&LibraryNotice::SuperlikeLimit {
                        urn: urn.to_string(),
                    });
                }
                false
            }
        }
    }

    async fn remove_superlike(&self, urn: &str) -> bool {
        self.mark_superliked(urn, false, false, true);
        let call = Call::delete(format!("/superlikes/{}", segment(urn)));
        let answer = self.0.api.call::<SuperlikeQuota>(call).await;
        self.marks().writing.remove(urn);
        match answer {
            Ok(quota) => {
                self.remember_quota(quota);
                self.invalidate(|key| *key == ListKey::Superlikes);
                self.owned_changed();
                true
            }
            Err(error) => {
                tracing::warn!("[Library] superlike removal failed, rolling back: {error}");
                self.flag(urn, |flags| flags.superliked = true);
                self.push_liked();
                false
            }
        }
    }

    fn mark_superliked(&self, urn: &str, on: bool, flip_like: bool, writing: bool) {
        let before = {
            let mut marks = self.marks();
            if writing {
                marks.writing.insert(urn.to_string());
                if on {
                    marks.dropped.remove(urn);
                }
            }
            marks.mark_touched(urn.to_string(), tokio::time::Instant::now());
            self.set_flags(&mut marks, urn, |flags| {
                flags.superliked = on;
                if flip_like {
                    flags.liked = on;
                }
            })
        };
        if flip_like && before.liked != on {
            self.shift_my_likes(if on { 1 } else { -1 });
            self.patch_likes(urn, on);
            self.drop_all_likes();
            self.publish_counts();
        }
        self.push_liked();
    }

    fn remember_quota(&self, quota: SuperlikeQuota) {
        {
            let mut marks = self.marks();
            marks.quota = Some(quota);
            marks.quota_at = Some((Instant::now(), self.0.auth.premium()));
        }
        self.publish_counts();
    }
}
