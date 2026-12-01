use sc_chat::{ChatError, ConvId, HistoryQuery, ThreadSnapshot};
use sc_rpc::RpcError;

use super::window::posted;
use super::{ChatLoad, JUMP_PAGES, PAGE, THREADS_MAX, Thread, Window};
use crate::chat::{Chat, State};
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
            thread.turn += 1;
            let turn = thread.turn;
            state.nav.view = ChatView::Thread;
            state.nav.conv = Some(conv);
            (turn, evict(&mut state))
        };
        for gone in evicted {
            self.unpublish_thread(gone);
        }
        self.republish();
        self.refocus();
        self.publish_thread(conv);
        self.reload(conv, turn).await?;
        self.recover_album(conv).await;
        self.watch_people(conv);
        Ok(())
    }

    pub(crate) async fn close_thread(&self, conv: ConvId) {
        self.flush_draft(conv).await;
        let closed = {
            let mut state = self.state();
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
        self.republish();
        self.refocus();
    }

    pub(crate) async fn reload(&self, conv: ConvId, turn: u64) -> Result<(), RpcError> {
        let opened = self.0.runtime.open(conv).await;
        let failed = {
            let mut state = self.state();
            let Some(thread) = state.threads.get_mut(&conv).filter(|t| t.turn == turn) else {
                return Ok(());
            };
            match opened {
                Ok(snapshot) => {
                    adopt(thread, snapshot);
                    None
                }
                Err(ChatError::NotFound) => {
                    thread.load = ChatLoad::Gone;
                    None
                }
                Err(error) => {
                    thread.load = ChatLoad::Failed;
                    Some(error)
                }
            }
        };
        self.settle_thread(conv).await;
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
            (thread.turn, thread.window.oldest())
        };
        self.publish_thread(conv);
        let (turn, before) = asked;
        let page = self.0.runtime.history(conv, query(before, None)).await;
        {
            let mut state = self.state();
            if let Some(thread) = state.threads.get_mut(&conv).filter(|t| t.turn == turn) {
                thread.loading_before = false;
                if let Ok(page) = &page {
                    thread.window.absorb_page(page.messages.clone());
                    thread.window.more_before = page.more;
                    thread.window.trim(true);
                }
            }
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
            (thread.turn, thread.window.newest())
        };
        self.publish_thread(conv);
        let (turn, after) = asked;
        let page = self.0.runtime.history(conv, query(None, after)).await;
        let end = page.as_ref().is_ok_and(|page| !page.more);
        let latest = match end {
            true => self.0.runtime.open(conv).await.ok(),
            false => None,
        };
        {
            let mut state = self.state();
            if let Some(thread) = state.threads.get_mut(&conv).filter(|t| t.turn == turn) {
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
        }
        self.settle_thread(conv).await;
        page.map(|_| ()).map_err(rpc_error)
    }

    pub(crate) async fn jump(&self, conv: ConvId, seq: sc_chat::Seq) -> Result<(), RpcError> {
        let found = {
            let mut state = self.state();
            let Some(thread) = state.threads.get_mut(&conv) else {
                return Err(RpcError::new("closed", "the thread is not open"));
            };
            let found = thread.window.by_seq(seq).map(|message| message.client_id);
            thread.anchor = found;
            found.map(|_| ()).ok_or(thread.turn)
        };
        let turn = match found {
            Ok(()) => {
                self.publish_thread(conv);
                return Ok(());
            }
            Err(turn) => turn,
        };
        if self.newest_of(conv).is_some_and(|newest| seq > newest) {
            self.detach_to_latest(conv, turn).await?;
        }
        for _ in 0..JUMP_PAGES {
            let oldest = self
                .state()
                .threads
                .get(&conv)
                .and_then(|t| t.window.oldest());
            if oldest.is_some_and(|oldest| oldest <= seq) {
                break;
            }
            let page = self
                .0
                .runtime
                .history(conv, query(oldest, None))
                .await
                .map_err(rpc_error)?;
            let mut state = self.state();
            let Some(thread) = state.threads.get_mut(&conv).filter(|t| t.turn == turn) else {
                return Ok(());
            };
            let more = page.more;
            thread.window.absorb_page(page.messages);
            thread.window.more_before = more;
            if !more {
                break;
            }
        }
        {
            let mut state = self.state();
            if let Some(thread) = state.threads.get_mut(&conv).filter(|t| t.turn == turn) {
                let target = thread
                    .window
                    .messages
                    .iter()
                    .rev()
                    .find(|message| message.seq.is_some_and(|at| at > 0 && at <= seq))
                    .map(|message| message.client_id);
                if let Some(target) = target {
                    thread.window.center(target);
                }
                thread.anchor = target;
            }
        }
        self.settle_thread(conv).await;
        Ok(())
    }

    async fn detach_to_latest(&self, conv: ConvId, turn: u64) -> Result<(), RpcError> {
        let latest = self.0.runtime.open(conv).await.map_err(rpc_error)?;
        let mut state = self.state();
        if let Some(thread) = state.threads.get_mut(&conv).filter(|t| t.turn == turn) {
            thread.window = Window::default();
            thread.window.more_before = latest.more_before;
            thread.window.absorb_page(latest.messages);
        }
        Ok(())
    }

    pub(crate) async fn reattach(&self, conv: ConvId) -> Result<(), RpcError> {
        let turn = {
            let state = self.state();
            match state.threads.get(&conv) {
                Some(thread) if thread.window.more_after => thread.turn,
                _ => return Ok(()),
            }
        };
        self.detach_to_latest(conv, turn).await?;
        self.settle_thread(conv).await;
        Ok(())
    }

    fn newest_of(&self, conv: ConvId) -> Option<sc_chat::Seq> {
        self.state().threads.get(&conv)?.window.newest()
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
            .filter(|(id, _)| state.nav.conv != Some(**id))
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
