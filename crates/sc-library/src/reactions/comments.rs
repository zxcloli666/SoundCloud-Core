use std::collections::HashMap;
use std::time::Duration;

use sc_api::Call;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::keys::segment;
use crate::library::{Library, now_ms};
use crate::reactions::remote;

pub const COMMENT_LIKE_FAMILY: &str = "comment_like:";

const BATCH: usize = 40;
const FRESH_MS: u64 = 30_000;
const READ_FRESH: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct CommentLike {
    pub liked: bool,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) struct CommentReading {
    #[serde(alias = "commentUrn")]
    pub comment_urn: String,
    pub liked: bool,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CommentMark {
    pub like: CommentLike,
    pub track: String,
    pub touched_at: u64,
}

#[derive(Deserialize)]
struct LikesReply {
    comments: Vec<CommentReading>,
}

impl Library {
    pub async fn comment_likes_read(&self, track: &str, comments: Vec<String>) {
        if !remote(track) || self.talk().reads_off() {
            return;
        }
        let fresh: Vec<String> = {
            let mut talk = self.talk();
            talk.use_track(track);
            comments
                .into_iter()
                .filter(|urn| !urn.is_empty() && talk.claim_read(track, urn, READ_FRESH))
                .collect()
        };
        for batch in fresh.chunks(BATCH) {
            let list: Vec<String> = batch.iter().map(|urn| segment(urn)).collect();
            let path = format!(
                "/tracks/{}/comments/likes?comments={}",
                segment(track),
                list.join(",")
            );
            match self.0.api.call::<LikesReply>(Call::get(path)).await {
                Ok(reply) => {
                    let changed = seed(&mut self.talk().comments, track, reply.comments, now_ms());
                    self.publish_comment_likes(&changed);
                }
                Err(error) => {
                    let mut talk = self.talk();
                    for urn in batch {
                        talk.drop_read(urn);
                    }
                    drop(talk);
                    self.refused(&error, false);
                }
            }
        }
    }

    pub async fn like_comment(&self, track: &str, comment: &str, liked: bool) -> bool {
        {
            let mut talk = self.talk();
            talk.use_track(track);
            shift(&mut talk.comments, track, comment, liked, now_ms());
        }
        self.publish_comment_likes(&[comment.to_string()]);
        let path = format!(
            "/comments/{}/like?trackUrn={}",
            segment(comment),
            segment(track)
        );
        let call = if liked {
            Call::put(path)
        } else {
            Call::delete(path)
        };
        let Err(error) = self.0.api.call::<IgnoredAny>(call).await else {
            return true;
        };
        tracing::warn!("[Library] comment like failed, rolling back: {error}");
        {
            let mut talk = self.talk();
            let same = talk
                .comments
                .get(comment)
                .is_some_and(|mark| mark.like.liked == liked);
            if same {
                shift(&mut talk.comments, track, comment, !liked, now_ms());
            }
        }
        self.publish_comment_likes(&[comment.to_string()]);
        self.refused(&error, true);
        false
    }

    pub(crate) fn publish_comment_likes(&self, urns: &[String]) {
        let talk = self.talk();
        for urn in urns {
            match talk.comments.get(urn) {
                Some(mark) => {
                    if self
                        .0
                        .comment_likes
                        .read(urn, |known| *known != mark.like)
                        .unwrap_or(true)
                    {
                        self.0.comment_likes.set(urn, mark.like);
                    }
                }
                None => {
                    self.0.comment_likes.remove(urn);
                }
            }
        }
    }
}

pub(crate) fn seed(
    known: &mut HashMap<String, CommentMark>,
    track: &str,
    readings: Vec<CommentReading>,
    now: u64,
) -> Vec<String> {
    let mut changed = Vec::new();
    for reading in readings {
        let fresh = known
            .get(&reading.comment_urn)
            .is_some_and(|mark| now.saturating_sub(mark.touched_at) < FRESH_MS);
        if fresh {
            continue;
        }
        known.insert(
            reading.comment_urn.clone(),
            CommentMark {
                like: CommentLike {
                    liked: reading.liked,
                    count: reading.count,
                },
                track: track.to_string(),
                touched_at: 0,
            },
        );
        changed.push(reading.comment_urn);
    }
    changed
}

pub(crate) fn shift(
    known: &mut HashMap<String, CommentMark>,
    track: &str,
    urn: &str,
    liked: bool,
    now: u64,
) {
    let before = known.get(urn).map(|mark| mark.like).unwrap_or_default();
    let step = match (before.liked, liked) {
        (false, true) => 1,
        (true, false) => -1,
        _ => 0,
    };
    let count = (i64::from(before.count) + step).max(0) as u32;
    known.insert(
        urn.to_string(),
        CommentMark {
            like: CommentLike { liked, count },
            track: track.to_string(),
            touched_at: now,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACK: &str = "soundcloud:tracks:1";
    const URN: &str = "soundcloud:comments:1";

    fn reading(liked: bool, count: u32) -> Vec<CommentReading> {
        vec![CommentReading {
            comment_urn: URN.to_string(),
            liked,
            count,
        }]
    }

    fn like(known: &HashMap<String, CommentMark>) -> Option<CommentLike> {
        known.get(URN).map(|mark| mark.like)
    }

    #[test]
    fn a_like_adds_one_to_the_count_and_an_unlike_takes_it_back() {
        let mut known = HashMap::new();
        seed(&mut known, TRACK, reading(false, 2), 0);
        shift(&mut known, TRACK, URN, true, 0);
        assert_eq!(
            like(&known),
            Some(CommentLike {
                liked: true,
                count: 3
            })
        );
        shift(&mut known, TRACK, URN, false, 0);
        assert_eq!(
            like(&known),
            Some(CommentLike {
                liked: false,
                count: 2
            })
        );
    }

    #[test]
    fn repeating_the_same_state_does_not_move_the_count() {
        let mut known = HashMap::new();
        seed(&mut known, TRACK, reading(true, 5), 0);
        shift(&mut known, TRACK, URN, true, 0);
        assert_eq!(like(&known).map(|like| like.count), Some(5));
    }

    #[test]
    fn the_count_never_goes_below_zero() {
        let mut known = HashMap::new();
        shift(&mut known, TRACK, URN, false, 0);
        assert_eq!(like(&known).map(|like| like.count), Some(0));
    }

    #[test]
    fn a_reading_does_not_overwrite_a_fresh_local_change() {
        let mut known = HashMap::new();
        seed(&mut known, TRACK, reading(false, 1), 0);
        shift(&mut known, TRACK, URN, true, 1_000);
        seed(&mut known, TRACK, reading(false, 1), 10_000);
        assert_eq!(like(&known).map(|like| like.liked), Some(true));
        seed(&mut known, TRACK, reading(false, 1), 40_000);
        assert_eq!(like(&known).map(|like| like.liked), Some(false));
    }
}
