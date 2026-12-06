use std::time::Duration;

use sc_api::{ApiError, Call};
use serde::Deserialize;
use tokio::time::Instant;

use crate::keys::{ListKey, segment};
use crate::library::Library;
use crate::reactions::remote;

const CHECK_FRESH: Duration = Duration::from_secs(5 * 60);

#[derive(Deserialize)]
struct Liked {
    liked: bool,
}

#[derive(Deserialize)]
struct Disliked {
    disliked: bool,
}

impl Library {
    pub async fn follow(&self, urn: &str, on: bool) -> bool {
        let Some(me) = self.me() else {
            return false;
        };
        if urn == me {
            return false;
        }
        let before_flag = self.reaction(urn).followed;
        let prev_followers = self
            .0
            .entities
            .user(urn)
            .and_then(|u| u.user.followers_count);
        let prev_followings = self
            .0
            .entities
            .user(&me)
            .and_then(|u| u.user.followings_count);
        let delta = if on { 1i64 } else { -1i64 };
        let next_followers = prev_followers.map(|c| (i64::from(c) + delta).max(0) as u32);
        let next_followings = prev_followings.map(|c| (i64::from(c) + delta).max(0) as u32);

        self.flag(urn, |flags| flags.followed = on);
        if before_flag != on {
            if let Some(count) = next_followers {
                self.guard_user_followers(urn, count);
                self.0
                    .entities
                    .update_user(urn, |u| u.user.followers_count = Some(count));
            }
            if let Some(count) = next_followings {
                self.guard_user_followings(&me, count);
                self.0
                    .entities
                    .update_user(&me, |u| u.user.followings_count = Some(count));
            }
        }
        let known = self.0.entities.user(urn).is_some();
        let removed_at = self.patch_followings(urn, on, known);

        let path = format!("/me/followings/{}", segment(urn));
        let call = if on {
            Call::put(path)
        } else {
            Call::delete(path)
        };
        match self.write(call).await {
            Ok(()) => {
                if before_flag != on {
                    if let Some(count) = next_followers {
                        self.guard_user_followers(urn, count);
                    }
                    if let Some(count) = next_followings {
                        self.guard_user_followings(&me, count);
                    }
                }
                self.invalidate(|key| {
                    *key == ListKey::Followings
                        || *key
                            == ListKey::User {
                                urn: urn.to_owned(),
                            }
                        || *key
                            == ListKey::UserFollowers {
                                urn: urn.to_owned(),
                            }
                });
                self.owned_changed();
                true
            }
            Err(error) => {
                tracing::warn!("[Library] follow failed, rolling back: {error}");
                self.flag(urn, |flags| flags.followed = before_flag);
                if before_flag != on {
                    if let Some(prev) = prev_followers {
                        self.drop_user_followers_guard(urn);
                        self.0
                            .entities
                            .update_user(urn, |u| u.user.followers_count = Some(prev));
                    }
                    if let Some(prev) = prev_followings {
                        self.drop_user_followings_guard(&me);
                        self.0
                            .entities
                            .update_user(&me, |u| u.user.followings_count = Some(prev));
                    }
                }
                self.restore_followings(urn, on, removed_at);
                false
            }
        }
    }

    fn patch_followings(&self, urn: &str, on: bool, known: bool) -> Option<usize> {
        let mut removed_at = None;
        self.patch_list(&ListKey::Followings, |query| {
            let at = query.items.iter().position(|item| item == urn);
            match (on, at) {
                (true, None) if known => {
                    query.items.insert(0, urn.to_string());
                    true
                }
                (false, Some(pos)) => {
                    query.items.remove(pos);
                    removed_at = Some(pos);
                    true
                }
                _ => false,
            }
        });
        removed_at
    }

    fn restore_followings(&self, urn: &str, attempted_on: bool, removed_at: Option<usize>) {
        self.patch_list(&ListKey::Followings, |query| {
            if attempted_on {
                if let Some(pos) = query.items.iter().position(|item| item == urn) {
                    query.items.remove(pos);
                    return true;
                }
            } else if let Some(pos) = removed_at
                && !query.items.iter().any(|item| item == urn)
            {
                let at = pos.min(query.items.len());
                query.items.insert(at, urn.to_string());
                return true;
            }
            false
        });
    }

    pub async fn like_playlist(&self, urn: &str, liked: bool) -> bool {
        self.mark_playlist(urn, liked);
        let path = format!("/likes/playlists/{}", segment(urn));
        let call = if liked {
            Call::post(path)
        } else {
            Call::delete(path)
        };
        match self.write(call).await {
            Ok(()) => {
                let liked_playlists = ListKey::LikedPlaylists;
                self.later(self.0.timing.recheck, move |library| {
                    library.invalidate(|key| *key == liked_playlists)
                });
                true
            }
            Err(error) => {
                tracing::warn!("[Library] playlist like failed, rolling back: {error}");
                self.mark_playlist(urn, !liked);
                false
            }
        }
    }

    pub async fn check(&self, urn: &str) {
        let Some(me) = self.me() else {
            return;
        };
        if urn == me || !remote(urn) || !self.claim_check(urn) {
            return;
        }
        let answer = self.ask(urn, &me).await;
        let on = match answer {
            Ok(on) => on,
            Err(error) => {
                tracing::debug!("[Library] reaction check failed: {error}");
                self.marks().checked.remove(urn);
                return;
            }
        };
        let before = {
            let mut marks = self.marks();
            if marks.touched.contains(urn) {
                return;
            }
            self.set_flags(&mut marks, urn, |flags| match urn_kind(urn) {
                Kind::Track => flags.disliked = on,
                Kind::Playlist => flags.liked = on,
                Kind::User => flags.followed = on,
            })
        };
        if before.disliked != self.reaction(urn).disliked {
            self.push_disliked();
        }
    }

    async fn ask(&self, urn: &str, me: &str) -> Result<bool, ApiError> {
        let id = segment(urn);
        let api = &self.0.api;
        match urn_kind(urn) {
            Kind::Track => {
                let call = Call::get(format!("/dislikes/status/{id}"));
                api.call::<Disliked>(call)
                    .await
                    .map(|answer| answer.disliked)
            }
            Kind::Playlist => {
                let call = Call::get(format!("/likes/playlists/{id}"));
                api.call::<Liked>(call).await.map(|answer| answer.liked)
            }
            Kind::User => {
                let call = Call::get(format!("/users/{}/followings/{id}", segment(me)));
                api.call::<bool>(call).await
            }
        }
    }

    fn claim_check(&self, urn: &str) -> bool {
        let mut marks = self.marks();
        let known = marks.flags.get(urn).is_some_and(|flags| flags.disliked);
        if urn_kind(urn) == Kind::Track && (marks.dislikes_loaded || known) {
            return false;
        }
        let fresh = marks
            .checked
            .get(urn)
            .is_some_and(|at| at.elapsed() < CHECK_FRESH);
        if fresh {
            return false;
        }
        marks.checked.insert(urn.to_string(), Instant::now());
        true
    }

    fn mark_playlist(&self, urn: &str, liked: bool) {
        let before = self.flag(urn, |flags| flags.liked = liked);
        if before.liked == liked {
            return;
        }
        let known = self.0.entities.playlist(urn).is_some();
        self.0.entities.update_playlist(urn, |playlist| {
            let count = i64::from(playlist.likes_count.unwrap_or_default());
            let count = (count + if liked { 1 } else { -1 }).max(0);
            playlist.likes_count = Some(count as u32);
        });
        self.patch_list(&ListKey::LikedPlaylists, |query| {
            let at = query.items.iter().position(|item| item == urn);
            match (liked, at) {
                (true, None) if known => {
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
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Track,
    Playlist,
    User,
}

fn urn_kind(urn: &str) -> Kind {
    if urn.contains(":tracks:") {
        Kind::Track
    } else if urn.contains(":playlists:") {
        Kind::Playlist
    } else {
        Kind::User
    }
}
