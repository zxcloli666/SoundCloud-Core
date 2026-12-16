use sc_chat::{ConvId, Seq};

use super::super::ChatLoad;
use crate::chat::Chat;

impl Chat {
    pub(crate) async fn seen(&self, conv: ConvId, seq: Seq) {
        if seq <= 0 {
            return;
        }
        let foreground = *self.0.foreground.borrow();
        let (send, publish) = {
            let mut state = self.state();
            let focused = state.focus == Some(conv);
            let Some(thread) = state.threads.get_mut(&conv) else {
                return;
            };
            if seq <= thread.read {
                return;
            }
            let known = thread.window.by_seq(seq).is_some();
            if !known {
                if thread.load != ChatLoad::Ready {
                    thread.note_pending_seen(seq);
                }
                return;
            }
            if !foreground || !focused {
                thread.note_pending_seen(seq);
                return;
            }
            thread.read = seq;
            if thread.pending_seen.is_some_and(|pending| pending <= seq) {
                thread.pending_seen = None;
            }
            let publish = thread.caught_up() && thread.clear_unread();
            (true, publish)
        };
        if publish {
            self.publish_thread(conv);
        }
        if send {
            self.send_read_mark(conv, seq).await;
        }
    }

    pub(crate) fn take_pending_seen(&self, conv: ConvId) -> Option<Seq> {
        let foreground = *self.0.foreground.borrow();
        let (send, publish) = {
            let mut state = self.state();
            let focused = state.focus == Some(conv);
            if !foreground || !focused {
                return None;
            }
            let thread = state.threads.get_mut(&conv)?;
            if thread.load != ChatLoad::Ready {
                return None;
            }
            let seq = thread.pending_seen.take()?;
            if seq <= thread.read || thread.window.by_seq(seq).is_none() {
                return None;
            }
            thread.read = seq;
            let publish = thread.caught_up() && thread.clear_unread();
            (Some(seq), publish)
        };
        if publish {
            self.publish_thread(conv);
        }
        send
    }

    pub(crate) async fn flush_pending_seen(&self, conv: ConvId) {
        if let Some(seq) = self.take_pending_seen(conv) {
            self.send_read_mark(conv, seq).await;
        }
    }

    pub(crate) fn spawn_pending_seen(&self, conv: ConvId) {
        let Some(seq) = self.take_pending_seen(conv) else {
            return;
        };
        let weak = self.weak();
        self.0.handle.spawn(async move {
            if let Some(inner) = weak.upgrade() {
                Chat(inner).send_read_mark(conv, seq).await;
            }
        });
    }

    async fn send_read_mark(&self, conv: ConvId, seq: Seq) {
        if let Err(error) = self.0.runtime.mark_read(conv, seq).await {
            tracing::info!(%error, "chat read mark was not queued");
        }
    }
}
