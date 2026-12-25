use sc_chat::{ChatError, ConvId, HistoryQuery, ThreadSnapshot};
use sc_rpc::RpcError;

use super::window::posted;
use super::{ChatLoad, PAGE, THREADS_MAX, Thread, Window};
use crate::chat::{Chat, State};
use crate::conv::{avatar_media, note_webhook_media};
use crate::error::rpc_error;
use crate::nav::ChatView;

impl Chat {
    pub(crate) async fn open_thread(&self, conv: ConvId) -> Result<(), RpcError> {
        let (turn, evicted) = {
            let mut state = self.state();
            state.opened += 1;
            let opened = state.opened;
            let thread = state
                .threads
                .entry(conv)
                .or_insert_with(|| Thread::new(opened));
            thread.opened = opened;
            thread.loading_before = false;
            thread.loading_after = false;
            state.nav.view = ChatView::Thread;
            state.nav.conv = Some(conv);
            (opened, evict(&mut state))
        };
        for gone in evicted {
            self.unpublish_thread(gone);
        }
        self.clear_stale_drop();
        self.republish();
        self.refocus();
        self.publish_thread(conv);
        self.reload(conv, turn).await?;
        if self.current_thread(conv, turn) {
            self.recover_album(conv, turn).await;
            if self.current_thread(conv, turn) {
                self.watch_people(conv);
            }
        }
        Ok(())
    }

    fn current_thread(&self, conv: ConvId, turn: u64) -> bool {
        self.state()
            .threads
            .get(&conv)
            .is_some_and(|t| t.opened == turn)
    }

    pub(crate) async fn close_thread(&self, conv: ConvId) {
        let turn = self.state().threads.get(&conv).map(|t| t.opened);
        self.flush_draft(conv).await;
        let closed = {
            let mut state = self.state();
            if state.threads.get(&conv).map(|t| t.opened) != turn {
                return;
            }
            let dirty = state
                .threads
                .get(&conv)
                .is_some_and(|t| t.compose.dirty_draft());
            let closed = !dirty && state.threads.remove(&conv).is_some();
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

    pub(crate) async fn reload(&self, conv: ConvId, turn: u64) -> Result<(), RpcError> {
        let opened = self.0.runtime.open(conv).await;
        let failed = {
            let mut state = self.state();
            if !state.threads.get(&conv).is_some_and(|t| t.opened == turn) {
                return Ok(());
            }
            match opened {
                Ok(snapshot) => {
                    if let Some(media_id) = avatar_media(&snapshot.conversation) {
                        state.media.insert(media_id, conv);
                    }
                    note_webhook_media(&mut state.media, conv, &snapshot.messages);
                    if let Some(thread) = state.threads.get_mut(&conv) {
                        adopt(thread, snapshot);
                    }
                    None
                }
                Err(ChatError::NotFound) => {
                    if let Some(thread) = state.threads.get_mut(&conv) {
                        thread.load = ChatLoad::Gone;
                    }
                    None
                }
                Err(error) => {
                    if let Some(thread) = state.threads.get_mut(&conv) {
                        thread.load = ChatLoad::Failed;
                    }
                    Some(error)
                }
            }
        };
        self.settle_thread(conv).await;
        if failed.is_none() && self.current_thread(conv, turn) {
            self.flush_pending_seen(conv).await;
        }
        failed.map_or(Ok(()), |error| Err(rpc_error(error)))
    }

    pub(crate) async fn load_before(&self, conv: ConvId) -> Result<(), RpcError> {
        let asked = {
            let mut state = self.state();
            let Some(thread) = state.threads.get_mut(&conv) else {
                return Ok(());
            };
            if thread.loading_before || !thread.window.more_before || thread.load != ChatLoad::Ready
            {
                return Ok(());
            }
            thread.loading_before = true;
            (thread.opened, thread.window.oldest())
        };
        self.publish_thread(conv);
        let (turn, before) = asked;
        let page = self.0.runtime.history(conv, query(before, None)).await;
        {
            let mut guard = self.state();
            let state = &mut *guard;
            let Some(thread) = state.threads.get_mut(&conv).filter(|t| t.opened == turn) else {
                return Ok(());
            };
            if let Ok(page) = &page {
                note_webhook_media(&mut state.media, conv, &page.messages);
                thread.window.absorb_page(page.messages.clone());
                thread.window.more_before = page.more;
                thread.window.trim(true);
            }
            thread.loading_before = false;
        }
        self.settle_thread(conv).await;
        page.map(|_| ()).map_err(rpc_error)
    }

    pub(crate) async fn load_after(&self, conv: ConvId) -> Result<(), RpcError> {
        let asked = {
            let mut state = self.state();
            let Some(thread) = state.threads.get_mut(&conv) else {
                return Ok(());
            };
            if thread.loading_after || !thread.window.more_after || thread.load != ChatLoad::Ready {
                return Ok(());
            }
            thread.loading_after = true;
            (thread.opened, thread.window.newest())
        };
        self.publish_thread(conv);
        let (turn, after) = asked;
        let page = self.0.runtime.history(conv, query(None, after)).await;
        let end = page.as_ref().is_ok_and(|page| !page.more);
        if end && !self.current_thread(conv, turn) {
            return Ok(());
        }
        let latest = match end {
            true => self.0.runtime.open(conv).await.ok(),
            false => None,
        };
        {
            let mut guard = self.state();
            let state = &mut *guard;
            let Some(thread) = state.threads.get_mut(&conv).filter(|t| t.opened == turn) else {
                return Ok(());
            };
            if let Ok(page) = &page {
                note_webhook_media(&mut state.media, conv, &page.messages);
            }
            if let Some(latest) = &latest {
                note_webhook_media(&mut state.media, conv, &latest.messages);
            }
            thread.loading_after = false;
            if let Ok(page) = &page {
                thread.window.absorb_page(page.messages.clone());
                thread.window.more_after = !end;
                if let Some(latest) = latest {
                    thread.window.absorb_page(latest.messages);
                }
                thread.window.trim(false);
            }
        }
        self.settle_thread(conv).await;
        page.map(|_| ()).map_err(rpc_error)
    }
}

fn adopt(thread: &mut Thread, snapshot: ThreadSnapshot) {
    let summary = snapshot.conversation;
    let first = thread.load != ChatLoad::Ready;
    let floor = snapshot.messages.iter().filter_map(posted).min();
    if first {
        let unread = summary.unread > 0 && summary.last_read_seq < summary.last_seq;
        thread.unread_after = unread.then_some(summary.last_read_seq);
        thread.unread_count = summary.unread;
        thread.read = summary.last_read_seq;
        if let Some(draft) = &snapshot.draft {
            thread.compose.seed_draft(draft);
        }
    } else if summary.unread > 0 && summary.last_read_seq < summary.last_seq {
        thread.unread_after = Some(summary.last_read_seq);
        thread.unread_count = summary.unread;
        thread.read = thread.read.max(summary.last_read_seq);
    } else {
        thread.read = thread.read.max(summary.last_read_seq);
        thread.unread_after = None;
        thread.unread_count = 0;
    }
    if thread.window.more_after {
        thread.window = Window::default();
    }
    if thread.window.messages.is_empty() {
        thread.window.more_before = snapshot.more_before;
    }
    thread.window.absorb_page(snapshot.messages);
    if let Some(floor) = floor.filter(|_| first && snapshot.more_before) {
        thread.window.keep_from(floor);
    }
    thread.marks = snapshot.marks;
    thread.summary = Some(summary);
    thread.load = ChatLoad::Ready;
}

fn query(before: Option<sc_chat::Seq>, after: Option<sc_chat::Seq>) -> HistoryQuery {
    HistoryQuery {
        before,
        after,
        limit: PAGE,
    }
}

fn evict(state: &mut State) -> Vec<ConvId> {
    let mut evicted = Vec::new();
    while state.threads.len() > THREADS_MAX {
        let oldest = state
            .threads
            .iter()
            .filter(|(id, t)| state.nav.conv != Some(**id) && !t.compose.dirty_draft())
            .min_by_key(|(_, thread)| thread.opened)
            .map(|(id, _)| *id);
        let Some(oldest) = oldest else {
            break;
        };
        state.threads.remove(&oldest);
        evicted.push(oldest);
    }
    evicted
}
