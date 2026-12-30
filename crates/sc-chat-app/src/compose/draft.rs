#[cfg(test)]
mod tests;

use std::sync::Arc;

use sc_chat::ConvId;
use tokio::sync::Mutex;

use super::rich::compose_rich;
use super::{Compose, ComposeMode};
use crate::chat::Chat;

pub(super) struct Submission {
    pub(super) opened: u64,
    turn: u64,
    rev: u64,
    target: Option<sc_chat::ClientId>,
    embeds: Vec<sc_chat::Embed>,
    user: Option<sc_chat::UserId>,
    post: Arc<Mutex<()>>,
}

impl Submission {
    pub(super) fn capture(opened: u64, compose: &Compose, user: Option<sc_chat::UserId>) -> Self {
        Self {
            user,
            opened,
            turn: compose.turn,
            rev: compose.rev,
            target: compose.target,
            embeds: compose.attached_embeds.clone(),
            post: compose.post.clone(),
        }
    }

    pub(super) fn belongs_to(&self, compose: &Compose, user: Option<&str>) -> bool {
        self.user.as_deref() == user && Arc::ptr_eq(&self.post, &compose.post)
    }

    pub(super) fn current(&self, compose: &Compose) -> bool {
        self.turn == compose.turn && self.rev == compose.rev && self.target == compose.target
    }

    pub(super) fn posted(
        &self,
        compose: &mut Compose,
        user: Option<&str>,
        album: Option<uuid::Uuid>,
    ) -> bool {
        if !self.belongs_to(compose, user) {
            return false;
        }
        if self.current(compose) {
            compose.pending_clear = true;
            compose.replace(String::new(), Vec::new());
            compose.turn += 1;
        }
        if compose.mode == ComposeMode::Reply && self.target == compose.target {
            compose.mode = ComposeMode::New;
            compose.target = None;
            compose.target_seq = None;
        }
        compose
            .attached_embeds
            .retain(|embed| !self.embeds.contains(embed));
        if album.is_some() && compose.album == album {
            compose.album = None;
            compose.attached.clear();
            compose.skipped.clear();
        }
        true
    }
}

impl Compose {
    pub(super) fn try_post(&self) -> Result<tokio::sync::OwnedMutexGuard<()>, sc_rpc::RpcError> {
        self.post
            .clone()
            .try_lock_owned()
            .map_err(|_| sc_rpc::RpcError::new("busy", "a message is already being sent"))
    }

    pub(crate) fn dirty_draft(&self) -> bool {
        let (text, picks) = self.draft();
        self.pending_clear || text != self.saved.0 || picks != self.saved.1
    }

    fn draft(&self) -> (&str, &[super::MentionPick]) {
        if let (ComposeMode::Edit, Some((text, picks))) = (self.mode, &self.stash) {
            (text, picks)
        } else {
            (&self.text, &self.picks)
        }
    }
}

impl Chat {
    pub(crate) async fn flush_draft(&self, conv: ConvId) {
        let Some(lock) = self
            .state()
            .threads
            .get(&conv)
            .map(|t| t.compose.draft_write.clone())
        else {
            return;
        };
        let _write = lock.lock().await;
        self.write_draft(conv, &lock).await;
    }

    pub(crate) async fn write_draft(&self, conv: ConvId, lock: &Arc<Mutex<()>>) {
        let (text, draft, revision) = {
            let state = self.state();
            let Some(thread) = state.threads.get(&conv) else {
                return;
            };
            let compose = &thread.compose;
            if !Arc::ptr_eq(lock, &compose.draft_write) || !compose.dirty_draft() {
                return;
            }
            let (text, picks) = compose.draft();
            let rich = (!text.trim().is_empty()).then(|| compose_rich(text, picks));
            ((text.to_owned(), picks.to_vec()), rich, compose.rev)
        };
        match self.0.runtime.save_draft(conv, draft).await {
            Ok(()) => {
                if let Some(thread) = self.state().threads.get_mut(&conv)
                    && Arc::ptr_eq(lock, &thread.compose.draft_write)
                {
                    if thread.compose.rev == revision {
                        thread.compose.pending_clear = false;
                    }
                    thread.compose.saved = text;
                }
                self.0.refresh.notify_one();
            }
            Err(error) => tracing::info!(%error, "chat draft was not saved"),
        }
    }
}
