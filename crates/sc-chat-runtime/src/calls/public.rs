use sc_chat::api::wire::LogEntry;
use sc_chat::{ChatResult, ConvId, ConversationSummary, Millis, PublicOpened, Seq, UserId};
use uuid::Uuid;

use super::convert;
use super::log::{PublicLog, PublicLogEntry};
use crate::Runtime;
use crate::bounds::LOG_MAX;

impl Runtime {
    pub async fn open_public(&self) -> ChatResult<PublicOpened> {
        let core = self.ready()?;
        let opened = core.sync.open_public().await?;
        core.sync.kick();
        Ok(opened)
    }

    pub async fn public_moderator(&self, user_id: &str, on: bool) -> ChatResult<()> {
        self.inner.api.public_moderator(user_id, on).await
    }

    pub async fn public_mute(
        &self,
        user_id: &str,
        seconds: u32,
        reason: Option<String>,
    ) -> ChatResult<Millis> {
        let muted = self
            .inner
            .api
            .public_mute(user_id, seconds, reason.as_deref())
            .await?;
        Ok(muted.until)
    }

    pub async fn public_unmute(&self, user_id: &str) -> ChatResult<()> {
        self.inner.api.public_unmute(user_id).await
    }

    pub async fn public_ban(&self, user_id: &str, reason: Option<String>) -> ChatResult<()> {
        self.inner.api.public_ban(user_id, reason.as_deref()).await
    }

    pub async fn public_unban(&self, user_id: &str) -> ChatResult<()> {
        self.inner.api.public_unban(user_id).await
    }

    pub async fn public_slow_mode(
        &self,
        conversation_id: ConvId,
        seconds: u32,
    ) -> ChatResult<ConversationSummary> {
        self.inner.api.public_slow_mode(seconds).await?;
        self.kick();
        self.refresh_conversation(conversation_id).await
    }

    pub async fn public_log(
        &self,
        before: Option<Uuid>,
        limit: Option<u32>,
    ) -> ChatResult<PublicLog> {
        let page = self
            .inner
            .api
            .public_log(before, limit.map(|limit| limit.clamp(1, LOG_MAX)))
            .await?;
        let mut ids: Vec<UserId> = Vec::new();
        for entry in &page.entries {
            for id in [Some(entry.by.clone()), target_user(entry)]
                .into_iter()
                .flatten()
            {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        let people = self.named(ids).await?;
        let find = |id: &str| {
            people
                .iter()
                .find(|user| user.id == id)
                .cloned()
                .unwrap_or_else(|| convert::bare(id))
        };
        let entries = page
            .entries
            .iter()
            .map(|entry| PublicLogEntry {
                id: entry.id,
                by: find(&entry.by),
                action: entry.action.clone(),
                user: target_user(entry).map(|id| find(&id)),
                seq: target_seq(entry),
                until: entry.detail.get("until").and_then(|value| value.as_i64()),
                seconds: entry
                    .detail
                    .get("seconds")
                    .and_then(|value| value.as_u64())
                    .and_then(|seconds| u32::try_from(seconds).ok()),
                reason: entry
                    .detail
                    .get("reason")
                    .and_then(|value| value.as_str())
                    .map(str::to_owned),
                ts: entry.ts,
            })
            .collect();
        Ok(PublicLog {
            entries,
            next: page.next,
        })
    }
}

fn target_user(entry: &LogEntry) -> Option<UserId> {
    if let Some(user) = entry.target.strip_prefix("user:") {
        return Some(user.to_owned());
    }
    if entry.target.starts_with("message:") {
        return entry
            .detail
            .get("author")
            .and_then(|value| value.as_str())
            .map(str::to_owned);
    }
    if entry.target.starts_with("conversation:") {
        return None;
    }
    Some(entry.target.clone())
}

fn target_seq(entry: &LogEntry) -> Option<Seq> {
    entry
        .target
        .strip_prefix("message:")
        .and_then(|rest| rest.rsplit(':').next())
        .and_then(|seq| seq.parse().ok())
}
