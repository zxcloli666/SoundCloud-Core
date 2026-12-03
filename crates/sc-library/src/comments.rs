use std::collections::{HashMap, HashSet};

use sc_api::Call;
use sc_i18n::text;
use sc_model::Comment;
use sc_rpc::RpcError;
use serde::de::IgnoredAny;
use serde_json::json;
use tokio::task::AbortHandle;

use crate::LibraryNotice;
use crate::items::Item;
use crate::keys::{ListKey, segment};
use crate::library::{Library, lock, now_ms};

const PENDING: &str = "pending:comment:";

#[derive(Default)]
pub(crate) struct CommentDeletes {
    pending: HashMap<String, PendingCommentDelete>,
    hidden: HashSet<String>,
}

struct PendingCommentDelete {
    track: String,
    task: AbortHandle,
}

impl Library {
    pub async fn post_comment(
        &self,
        track: &str,
        body: &str,
        timestamp: Option<u32>,
    ) -> Result<String, RpcError> {
        let body = body.trim();
        if body.is_empty() {
            return Err(RpcError::new("empty_comment", "the comment is empty"));
        }
        let Some(user) = self.0.auth.session().user else {
            return Err(RpcError::new("signed_out", "sign in to comment"));
        };
        let pending = format!("{PENDING}{}", self.edits().next());
        let comment = Comment {
            id: 0,
            urn: pending.clone(),
            body: body.to_string(),
            created_at: chrono::DateTime::from_timestamp_millis(now_ms() as i64)
                .map(|at| at.to_rfc3339())
                .unwrap_or_default(),
            timestamp,
            track_id: sc_model::track_id(track)
                .and_then(|id| id.parse().ok())
                .unwrap_or_default(),
            user: user.user,
        };
        let key = ListKey::Comments {
            urn: track.to_string(),
        };
        self.0.entities.put(&Item::Comment(Box::new(comment)));
        self.count_comment(track, true);
        self.patch_list(&key, |query| {
            query.items.insert(0, pending.clone());
            true
        });
        let path = format!("/tracks/{}/comments", segment(track));
        let call = Call::post(path)
            .json(&json!({ "comment": { "body": body, "timestamp": timestamp.unwrap_or(0) } }));
        let result = self.0.api.call::<Option<Comment>>(call).await;
        let posted = match result {
            Ok(posted) => posted,
            Err(error) => {
                self.count_comment(track, false);
                self.patch_list(&key, |query| {
                    let before = query.items.len();
                    query.items.retain(|urn| *urn != pending);
                    query.items.len() != before
                });
                self.0.entities.comments.remove(&pending);
                return Err(RpcError::new("failed", error.to_string()));
            }
        };
        self.note_write(&format!("/tracks/{}/comments", segment(track)));
        let urn = posted.as_ref().map(|posted| posted.urn.clone());
        if let Some(posted) = posted {
            self.0.entities.put(&Item::Comment(Box::new(posted)));
        }
        self.patch_list(&key, |query| {
            match &urn {
                Some(urn) if !query.items.contains(urn) => {
                    for item in query.items.iter_mut().filter(|item| **item == pending) {
                        *item = urn.clone();
                    }
                }
                _ => query.items.retain(|item| *item != pending),
            }
            true
        });
        self.0.entities.comments.remove(&pending);
        let missing = urn.is_none();
        self.invalidate(|known| match known {
            ListKey::TimedComments { urn } | ListKey::Track { urn } => urn == track,
            ListKey::Comments { urn } => missing && urn == track,
            _ => false,
        });
        Ok(urn.unwrap_or_default())
    }

    pub fn delete_comment(&self, track: &str, comment: &str) -> bool {
        if comment.trim().is_empty() {
            return false;
        }
        let wait = self.0.timing.comment_delete_undo;
        let generation = self.generation();
        {
            let mut deletes = lock(&self.0.comment_deletes);
            if deletes.hidden.contains(comment) {
                return false;
            }
            deletes.hidden.insert(comment.to_string());
            let weak = self.weak();
            let track_urn = track.to_string();
            let comment_urn = comment.to_string();
            let task = self.0.runtime.spawn(async move {
                tokio::time::sleep(wait).await;
                if let Some(inner) = weak.upgrade() {
                    Library(inner)
                        .finish_comment_delete(track_urn, comment_urn, generation)
                        .await;
                }
            });
            deletes.pending.insert(
                comment.to_string(),
                PendingCommentDelete {
                    track: track.to_string(),
                    task: task.abort_handle(),
                },
            );
        }
        self.publish_comments(track);
        let lang = self.lang();
        self.0.notice.emit(&LibraryNotice::CommentDeleted {
            track: track.to_string(),
            comment: comment.to_string(),
            message: text(lang, "library.comment_deleted"),
            undo_label: text(lang, "library.undo"),
            duration_ms: wait.as_millis().min(u128::from(u32::MAX)) as u32,
        });
        true
    }

    pub fn undo_comment_delete(&self, comment: &str) -> bool {
        let track = {
            let mut deletes = lock(&self.0.comment_deletes);
            let Some(pending) = deletes.pending.remove(comment) else {
                return false;
            };
            pending.task.abort();
            deletes.hidden.remove(comment);
            pending.track
        };
        self.publish_comments(&track);
        true
    }

    pub(crate) fn hidden_comments(&self) -> HashSet<String> {
        lock(&self.0.comment_deletes).hidden.clone()
    }

    pub(crate) fn cancel_comment_deletes(&self) {
        let mut deletes = lock(&self.0.comment_deletes);
        for (_, pending) in deletes.pending.drain() {
            pending.task.abort();
        }
        deletes.hidden.clear();
    }

    async fn finish_comment_delete(&self, track: String, comment: String, generation: u64) {
        if generation != self.generation() {
            return;
        }
        {
            let mut deletes = lock(&self.0.comment_deletes);
            if deletes.pending.remove(&comment).is_none() {
                return;
            }
        }
        let path = format!("/comments/{}", segment(&comment));
        let result = self.0.api.call::<IgnoredAny>(Call::delete(path)).await;
        if generation != self.generation() {
            return;
        }
        lock(&self.0.comment_deletes).hidden.remove(&comment);
        match result {
            Ok(_) => {
                self.count_comment(&track, false);
                for key in [
                    ListKey::Comments { urn: track.clone() },
                    ListKey::TimedComments { urn: track.clone() },
                ] {
                    self.patch_list(&key, |query| {
                        let before = query.items.len();
                        query.items.retain(|urn| urn != &comment);
                        query.items.len() != before
                    });
                }
                self.0.entities.comments.remove(&comment);
            }
            Err(error) => {
                tracing::warn!("[Library] comment delete failed, restoring: {error}");
                self.refused(&error, true);
                self.publish_comments(&track);
            }
        }
    }

    fn publish_comments(&self, track: &str) {
        self.publish(&ListKey::Comments {
            urn: track.to_string(),
        });
        self.publish(&ListKey::TimedComments {
            urn: track.to_string(),
        });
    }

    fn count_comment(&self, track: &str, up: bool) {
        let mut next = None;
        self.0.entities.update_track(track, |entity| {
            let count = entity.comment_count.unwrap_or_default();
            let updated = if up {
                count + 1
            } else {
                count.saturating_sub(1)
            };
            entity.comment_count = Some(updated);
            next = Some(updated);
        });
        if let Some(count) = next {
            self.guard_track_comment_count(track, count);
        }
    }
}
