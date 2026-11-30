use sc_api::Call;
use sc_model::Comment;
use sc_rpc::RpcError;
use serde_json::json;

use crate::items::Item;
use crate::keys::{ListKey, segment};
use crate::library::{Library, now_ms};

const PENDING: &str = "pending:comment:";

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
        self.patch_list(&key, |query| {
            query.items.insert(0, pending.clone());
            true
        });
        self.count_comment(track, true);
        let path = format!("/tracks/{}/comments", segment(track));
        let call = Call::post(path)
            .json(&json!({ "comment": { "body": body, "timestamp": timestamp.unwrap_or(0) } }));
        let result = self.0.api.call::<Option<Comment>>(call).await;
        let posted = match result {
            Ok(posted) => posted,
            Err(error) => {
                self.patch_list(&key, |query| {
                    let before = query.items.len();
                    query.items.retain(|urn| *urn != pending);
                    query.items.len() != before
                });
                self.0.entities.comments.remove(&pending);
                self.count_comment(track, false);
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

    fn count_comment(&self, track: &str, up: bool) {
        self.0.entities.tracks.update(track, |entity| {
            let count = entity.comment_count.unwrap_or_default();
            entity.comment_count = Some(if up {
                count + 1
            } else {
                count.saturating_sub(1)
            });
        });
    }
}
