use sc_chat::{ConvId, HistoryQuery, Seq};
use sc_rpc::RpcError;

use super::{JUMP_PAGES, PAGE, Window};
use crate::chat::Chat;
use crate::conv::note_webhook_media;
use crate::error::rpc_error;

impl Chat {
    pub(crate) async fn jump(&self, conv: ConvId, seq: Seq) -> Result<(), RpcError> {
        let found = {
            let mut state = self.state();
            let Some(thread) = state.threads.get_mut(&conv) else {
                return Err(RpcError::new("closed", "the thread is not open"));
            };
            let found = thread.window.by_seq(seq).map(|message| message.client_id);
            thread.anchor = found;
            found.map(|_| ()).ok_or(thread.opened)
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
            let oldest = {
                let state = self.state();
                let Some(thread) = state.threads.get(&conv).filter(|t| t.opened == turn) else {
                    return Ok(());
                };
                thread.window.oldest()
            };
            if oldest.is_some_and(|oldest| oldest <= seq) {
                break;
            }
            let page = self
                .0
                .runtime
                .history(
                    conv,
                    HistoryQuery {
                        before: oldest,
                        after: None,
                        limit: PAGE,
                    },
                )
                .await
                .map_err(rpc_error)?;
            let mut state = self.state();
            if !state.threads.get(&conv).is_some_and(|t| t.opened == turn) {
                return Ok(());
            }
            note_webhook_media(&mut state.media, conv, &page.messages);
            let Some(thread) = state.threads.get_mut(&conv) else {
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
            if let Some(thread) = state.threads.get_mut(&conv).filter(|t| t.opened == turn) {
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
        if state.threads.get(&conv).is_some_and(|t| t.opened == turn) {
            note_webhook_media(&mut state.media, conv, &latest.messages);
            if let Some(thread) = state.threads.get_mut(&conv) {
                thread.window = Window::default();
                thread.window.more_before = latest.more_before;
                thread.window.absorb_page(latest.messages);
            }
        }
        Ok(())
    }

    pub(crate) async fn reattach(&self, conv: ConvId) -> Result<(), RpcError> {
        let turn = {
            let state = self.state();
            match state.threads.get(&conv) {
                Some(thread) if thread.window.more_after => thread.opened,
                _ => return Ok(()),
            }
        };
        self.detach_to_latest(conv, turn).await?;
        self.settle_thread(conv).await;
        Ok(())
    }

    fn newest_of(&self, conv: ConvId) -> Option<Seq> {
        self.state().threads.get(&conv)?.window.newest()
    }
}
