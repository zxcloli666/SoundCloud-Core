use std::collections::HashMap;

use sc_chat::ConvId;

use super::{THREADS_MAX, Thread};
use crate::chat::Chat;
use crate::nav::ChatView;

impl Chat {
    pub(crate) async fn close_thread(&self, conv: ConvId) {
        let pending = self.state().threads.get(&conv).map(|t| {
            (
                t.opened,
                t.compose.post.clone(),
                t.compose.draft_write.clone(),
            )
        });
        let turn = pending.as_ref().map(|(opened, _, _)| *opened);
        let _guards = if let Some((_, post, draft)) = pending {
            let post = post.lock_owned().await;
            let write = draft.clone().lock_owned().await;
            self.write_draft(conv, &draft).await;
            Some((post, write))
        } else {
            None
        };
        let closed = {
            let mut state = self.state();
            if state.threads.get(&conv).map(|t| t.opened) != turn {
                return;
            }
            let closed = state.threads.remove(&conv).is_some();
            if state.nav.conv == Some(conv) {
                state.nav.view = ChatView::List;
                state.nav.conv = None;
            }
            closed
        };
        if closed {
            self.unpublish_thread(conv);
        }
        self.clear_stale_drop();
        self.republish();
        self.refocus();
    }
}

pub(super) fn make_space(
    threads: &mut HashMap<ConvId, Thread>,
    current: Option<ConvId>,
    conv: ConvId,
) -> Option<ConvId> {
    if threads.contains_key(&conv) || threads.len() < THREADS_MAX {
        return None;
    }
    let clean = threads
        .iter()
        .filter(|(id, t)| {
            current != Some(**id)
                && !t.compose.dirty_draft()
                && t.compose.draft_write.try_lock().is_ok()
                && t.compose.post.try_lock().is_ok()
        })
        .min_by_key(|(_, thread)| thread.opened)
        .map(|(id, _)| *id);
    let oldest = clean.or_else(|| {
        threads
            .iter()
            .filter(|(id, _)| current != Some(**id))
            .min_by_key(|(_, thread)| thread.opened)
            .map(|(id, _)| *id)
    })?;
    threads.remove(&oldest);
    Some(oldest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn pending_draft_write_keeps_an_apparently_clean_thread_alive() {
        let mut threads: HashMap<_, _> = (1..=THREADS_MAX as u64)
            .map(|n| (Uuid::from_u128(n.into()), Thread::new(n)))
            .collect();
        let oldest = Uuid::from_u128(1);
        let lock = threads.get(&oldest).unwrap().compose.draft_write.clone();
        let active = lock.blocking_lock();
        let incoming = Uuid::from_u128(20);
        assert_eq!(
            make_space(&mut threads, None, incoming),
            Some(Uuid::from_u128(2))
        );
        assert!(threads.contains_key(&oldest));
        drop(active);
        threads.insert(incoming, Thread::new(20));
        assert_eq!(
            make_space(&mut threads, None, Uuid::from_u128(21)),
            Some(oldest)
        );
    }

    #[test]
    fn make_space_evicts_oldest_even_when_all_threads_have_dirty_drafts() {
        let mut threads: HashMap<_, _> = (1..=THREADS_MAX as u64)
            .map(|n| {
                let mut thread = Thread::new(n);
                thread.compose.replace(format!("draft {n}"), Vec::new());
                (Uuid::from_u128(n.into()), thread)
            })
            .collect();
        let oldest = Uuid::from_u128(1);
        let current = Some(oldest);
        assert_eq!(
            make_space(&mut threads, current, Uuid::from_u128(20)),
            Some(Uuid::from_u128(2))
        );
        assert!(threads.contains_key(&oldest));
    }
}
