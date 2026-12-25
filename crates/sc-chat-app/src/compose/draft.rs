use super::{Compose, ComposeMode, rich::compose_rich};
use crate::chat::Chat;
use sc_chat::ConvId;
use std::sync::Arc;
use tokio::sync::Mutex;

pub(super) struct Submission {
    pub(super) opened: u64,
    turn: u64,
    pub(super) rev: u64,
    target: Option<sc_chat::ClientId>,
    embeds: Vec<sc_chat::Embed>,
    pub(super) lock: Arc<Mutex<()>>,
}

impl Submission {
    pub(super) fn capture(opened: u64, compose: &Compose) -> Self {
        Self {
            opened,
            turn: compose.turn,
            rev: compose.rev,
            target: compose.target,
            embeds: compose.attached_embeds.clone(),
            lock: compose.draft_write.clone(),
        }
    }

    pub(super) fn current(&self, compose: &Compose) -> bool {
        self.turn == compose.turn && self.rev == compose.rev && self.target == compose.target
    }

    pub(super) fn posted(&self, compose: &mut Compose, album: Option<uuid::Uuid>) {
        if self.current(compose) {
            compose.mode = ComposeMode::New;
            compose.target = None;
            compose.target_seq = None;
            compose.replace(String::new(), Vec::new());
            compose.turn += 1;
        }
        compose
            .attached_embeds
            .retain(|embed| !self.embeds.contains(embed));
        if album.is_some() && compose.album == album {
            compose.album = None;
            compose.attached.clear();
            compose.skipped.clear();
        }
    }
}

impl Compose {
    pub(crate) fn dirty_draft(&self) -> bool {
        self.mode != ComposeMode::Edit && self.text != self.saved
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

    pub(super) async fn write_draft(&self, conv: ConvId, lock: &Arc<Mutex<()>>) {
        let (text, draft) = {
            let state = self.state();
            let Some(thread) = state.threads.get(&conv) else {
                return;
            };
            let compose = &thread.compose;
            if !Arc::ptr_eq(lock, &compose.draft_write) || !compose.dirty_draft() {
                return;
            }
            let rich =
                (!compose.text.is_empty()).then(|| compose_rich(&compose.text, &compose.picks));
            (compose.text.clone(), rich)
        };
        match self.0.runtime.save_draft(conv, draft).await {
            Ok(()) => {
                if let Some(thread) = self.state().threads.get_mut(&conv)
                    && Arc::ptr_eq(lock, &thread.compose.draft_write)
                {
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
        let sent = Submission::capture(1, &compose);
        compose.text = "next".into();
        compose.turn += 1;
        sent.posted(&mut compose, None);
        assert_eq!(compose.text, "next");
        let next = Submission::capture(1, &compose);
        next.posted(&mut compose, None);
        assert!(compose.text.is_empty());
    }

    #[test]
    fn only_a_confirmed_current_draft_can_be_discarded() {
        let mut compose = Compose::default();
        compose.replace("first".into(), vec![]);
        let pending = compose.text.clone();
        assert!(compose.dirty_draft());
        compose.replace("second".into(), vec![]);
        compose.saved = pending;
        assert!(compose.dirty_draft());
        compose.saved.clone_from(&compose.text);
        assert!(!compose.dirty_draft());
    }
}
