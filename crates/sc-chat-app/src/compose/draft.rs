use super::{Compose, ComposeMode, rich::compose_rich};
use crate::chat::Chat;
use sc_chat::ConvId;
use std::sync::Arc;
use tokio::sync::Mutex;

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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typing_without_a_programmatic_revision_survives_a_late_send() {
        let mut compose = Compose::default();
        compose.replace("sent".into(), vec![]);
        let sent = Submission::capture(1, &compose, None);
        compose.mode = ComposeMode::Reply;
        compose.text = "next".into();
        compose.turn += 1;
        sent.posted(&mut compose, None, None);
        assert_eq!(compose.text, "next");
        assert_eq!(compose.mode, ComposeMode::New);
        let next = Submission::capture(1, &compose, None);
        next.posted(&mut compose, None, None);
        assert!(compose.text.is_empty());
        assert!(compose.dirty_draft());
    }

    #[test]
    fn only_a_confirmed_current_draft_can_be_discarded() {
        let mut compose = Compose::default();
        compose.replace("first".into(), vec![]);
        let pending = compose.text.clone();
        assert!(compose.dirty_draft());
        compose.replace("second".into(), vec![]);
        compose.saved.0 = pending;
        assert!(compose.dirty_draft());
        compose.saved.0.clone_from(&compose.text);
        assert!(!compose.dirty_draft());
    }

    #[test]
    fn edit_keeps_the_unsaved_draft_including_mentions() {
        let mut compose = Compose::default();
        compose.replace(
            "@friend".into(),
            vec![super::super::MentionPick {
                name: "friend".into(),
                user_id: "one".into(),
            }],
        );
        compose.saved.0 = compose.text.clone();
        compose.stash = Some((compose.text.clone(), compose.picks.clone()));
        compose.mode = ComposeMode::Edit;
        compose.replace("edit".into(), vec![]);
        assert_eq!(compose.draft().0, "@friend");
        assert!(compose.dirty_draft());
        compose.saved = compose.stash.clone().unwrap();
        assert!(!compose.dirty_draft());
    }
}

#[cfg(test)]
mod submission_tests {
    use super::*;
    use crate::thread::Thread;

    #[test]
    fn delayed_send_clears_only_the_original_unchanged_composer() {
        let mut first = Thread::new(1);
        first.compose.replace("sent".into(), Vec::new());
        let sending = Submission::capture(first.opened, &first.compose, None);
        first.opened += 1;
        sending.posted(&mut first.compose, None, None);
        assert!(first.compose.text.is_empty());
        assert!(first.compose.pending_clear);

        let mut another = Thread::new(3);
        another.compose.replace("sent".into(), Vec::new());
        sending.posted(&mut another.compose, None, None);
        assert_eq!(another.compose.text, "sent");
        let later = Submission::capture(another.opened, &another.compose, None);
        another.opened += 1;
        another.compose.replace("next".into(), Vec::new());
        later.posted(&mut another.compose, None, None);
        assert_eq!(another.compose.text, "next");
    }

    #[test]
    fn old_account_cannot_finish_a_post_or_unstage_an_album() {
        let mut compose = Compose::default();
        let album = Some(uuid::Uuid::new_v4());
        compose.replace("sent".into(), Vec::new());
        compose.album = album;
        compose.attached.push(uuid::Uuid::new_v4());
        let sending = Submission::capture(1, &compose, Some("first".into()));
        assert!(!sending.posted(&mut compose, Some("second"), album));
        assert_eq!(compose.text, "sent");
        assert_eq!(compose.album, album);
        assert_eq!(compose.attached.len(), 1);
        assert!(sending.posted(&mut compose, Some("first"), album));
        assert!(compose.text.is_empty());
        assert!(compose.attached.is_empty());
        assert!(compose.album.is_none());
    }

    #[test]
    fn pending_post_locks_the_target_but_keeps_new_text() -> Result<(), sc_rpc::RpcError> {
        let mut compose = Compose::default();
        compose.replace("sent".into(), Vec::new());
        let post = compose.try_post()?;
        let sending = Submission::capture(1, &compose, None);
        assert!(compose.try_post().is_err());
        compose.replace("next".into(), Vec::new());
        assert!(sending.posted(&mut compose, None, None));
        drop(post);
        assert!(compose.try_post().is_ok());
        assert_eq!(compose.text, "next");
        Ok(())
    }
}
