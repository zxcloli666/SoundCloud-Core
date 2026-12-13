use std::collections::HashMap;

use sc_chat::sc_chat_wire::msg::is_webhook_user;
use sc_chat::{
    ConvId, ConversationKind, GoneEvent, HistoryQuery, Message, MessageBody, MessagesEvent, Seq,
    SyncEvent, SystemKind,
};

use super::ChatLoad;
use crate::chat::Chat;
use crate::conv::{avatar_media, note_webhook_media};

impl Chat {
    pub(crate) async fn settle_thread(&self, conv: ConvId) {
        loop {
            let (missing, seen) = match self.state().threads.get(&conv) {
                Some(thread) => (thread.missing_quotes(), thread.stamp),
                None => return,
            };
            let runtime = &self.0.runtime;
            let outbox = runtime.outbox(conv).await.ok();
            let pins = runtime
                .blocking(move |core| core.store.pins(conv))
                .await
                .ok();
            let quoted = runtime
                .blocking(move |core| quotes(core, conv, &missing))
                .await
                .unwrap_or_default();
            let finished = {
                let mut state = self.state();
                let Some(thread) = state.threads.get_mut(&conv) else {
                    return;
                };
                if thread.stamp != seen {
                    continue;
                }
                thread.stamp += 1;
                if let Some(outbox) = outbox {
                    thread.overlay.retain(|overlay| {
                        outbox
                            .iter()
                            .any(|entry| entry.client_id == overlay.item && !entry.failed)
                    });
                    thread.outbox = outbox;
                }
                if let Some(pins) = pins {
                    thread.pins = pins;
                }
                thread.quoted.extend(quoted);
                let outbox = thread.outbox.clone();
                thread.compose.settle(&outbox)
            };
            if finished {
                self.compose_changed(conv);
            }
            self.publish_thread(conv);
            self.publish_compose(conv);
            return;
        }
    }

    pub(crate) async fn on_messages(&self, event: &MessagesEvent) {
        let conv = event.conversation_id;
        let foreground = *self.0.foreground.borrow();
        let resolve_people = {
            let mut state = self.state();
            let auto_read = foreground && state.focus == Some(conv) && state.tail == Some(conv);
            if !state.threads.contains_key(&conv) {
                return;
            }
            note_webhook_media(&mut state.media, conv, &event.messages);
            let Some(thread) = state.threads.get_mut(&conv) else {
                return;
            };
            if auto_read && let Some(newest) = event.messages.iter().filter_map(|m| m.seq).max() {
                thread.read = thread.read.max(newest);
            }
            if let Some(summary) = thread.summary.as_mut() {
                for message in &event.messages {
                    if let MessageBody::System(sys) = &message.body {
                        if sys.kind == SystemKind::Ttl {
                            summary.ttl_s = sys.ttl_s;
                        } else if sys.kind == SystemKind::Renamed
                            && let Some(name) = &sys.name
                        {
                            summary.title = Some(name.clone());
                        }
                    }
                }
            }
            if thread.load != ChatLoad::Ready {
                thread.window.absorb_page(event.messages.clone());
            } else {
                thread.window.absorb_live(event.messages.clone());
            }
            if auto_read && thread.caught_up() {
                thread.clear_unread();
            }
            event.messages.iter().any(|m| {
                !m.sender.is_empty()
                    && !is_webhook_user(&m.sender)
                    && !state
                        .known_users
                        .get(&m.sender)
                        .is_some_and(|(u, _)| u.name != u.id)
            })
        };
        self.settle_thread(conv).await;
        if resolve_people {
            self.know_people(conv).await;
        }
    }

    pub(crate) async fn on_gone(&self, gone: &GoneEvent) {
        let mut touched = Vec::new();
        {
            let mut state = self.state();
            for conv in &gone.conversations {
                if let Some(thread) = state.threads.get_mut(conv) {
                    thread.load = ChatLoad::Gone;
                    thread.window = Default::default();
                    touched.push(*conv);
                }
            }
            let mut seqs: HashMap<ConvId, Vec<Seq>> = HashMap::new();
            for message in &gone.messages {
                seqs.entry(message.conversation_id)
                    .or_default()
                    .push(message.seq);
            }
            for (conv, seqs) in seqs {
                if let Some(thread) = state.threads.get_mut(&conv)
                    && thread.window.remove_seqs(&seqs)
                {
                    touched.push(conv);
                }
            }
        }
        for conv in touched {
            self.settle_thread(conv).await;
        }
    }

    pub(crate) async fn on_sync(&self, sync: &SyncEvent) {
        let mut touched = Vec::new();
        {
            let mut state = self.state();
            for summary in &sync.conversations {
                if let Some(media_id) = avatar_media(summary) {
                    state.media.insert(media_id, summary.id);
                }
                if let Some(thread) = state.threads.get_mut(&summary.id) {
                    let mut dirty = false;
                    if thread.summary.as_ref() != Some(summary) {
                        thread.summary = Some(summary.clone());
                        dirty = true;
                    }
                    if summary.unread == 0 || summary.last_read_seq >= summary.last_seq {
                        thread.read = thread.read.max(summary.last_read_seq);
                        dirty |= thread.clear_unread();
                    } else if thread.read < summary.last_seq
                        && thread.unread_count != summary.unread
                    {
                        thread.unread_count = summary.unread;
                        dirty = true;
                    }
                    if dirty {
                        touched.push(summary.id);
                    }
                }
            }
            for marks in &sync.marks {
                if let Some(thread) = state.threads.get_mut(&marks.conversation_id)
                    && thread.marks != marks.marks
                {
                    thread.marks = marks.marks.clone();
                    touched.push(marks.conversation_id);
                }
            }
        }
        touched.sort_unstable();
        touched.dedup();
        if sync.reset {
            for conv in self.open_threads() {
                let turn = self.state().threads.get(&conv).map(|thread| thread.turn);
                if let Some(turn) = turn {
                    let _ = self.reload(conv, turn).await;
                }
            }
            return;
        }
        for conv in touched {
            self.publish_thread(conv);
            self.publish_compose(conv);
        }
    }

    pub(crate) fn summary_changed(&self, summary: sc_chat::ConversationSummary) {
        let conv = summary.id;
        let changed = {
            let mut state = self.state();
            if let Some(media_id) = avatar_media(&summary) {
                state.media.insert(media_id, conv);
            }
            match state.threads.get_mut(&conv) {
                Some(thread) => {
                    let mut dirty = false;
                    let cleared = summary.unread == 0 || summary.last_read_seq >= summary.last_seq;
                    let next_unread = summary.unread;
                    let next_read = summary.last_read_seq;
                    let last_seq = summary.last_seq;
                    if thread.summary.as_ref() != Some(&summary) {
                        thread.summary = Some(summary);
                        dirty = true;
                    }
                    if cleared {
                        thread.read = thread.read.max(next_read);
                        dirty |= thread.clear_unread();
                    } else if thread.read < last_seq && thread.unread_count != next_unread {
                        thread.unread_count = next_unread;
                        dirty = true;
                    }
                    dirty
                }
                None => false,
            }
        };
        if changed {
            self.publish_thread(conv);
            self.publish_compose(conv);
        }
        self.0.refresh.notify_one();
    }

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

    pub(crate) fn watch_people(&self, conv: ConvId) {
        let weak = self.weak();
        self.0.handle.spawn(async move {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let chat = Chat(inner);
            let kind = chat
                .state()
                .threads
                .get(&conv)
                .and_then(|thread| thread.summary.as_ref().map(|summary| summary.kind));
            if matches!(
                kind,
                Some(ConversationKind::Group | ConversationKind::Public | ConversationKind::Room)
            ) {
                chat.load_members(conv).await;
            }
            chat.know_people(conv).await;
        });
    }
}

fn quotes(
    core: &sc_chat_runtime::Core,
    conv: ConvId,
    seqs: &[Seq],
) -> sc_chat::ChatResult<Vec<(Seq, Message)>> {
    let mut found = Vec::new();
    for seq in seqs {
        let exact = HistoryQuery {
            before: None,
            after: Some(seq - 1),
            limit: 1,
        };
        let page = core.store.messages(conv, &exact)?;
        if let Some(message) = page
            .messages
            .into_iter()
            .find(|message| message.seq == Some(*seq))
        {
            found.push((*seq, message));
        }
    }
    Ok(found)
}
