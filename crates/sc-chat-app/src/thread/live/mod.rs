mod seen;
mod settle;

use std::collections::HashMap;

use sc_chat::sc_chat_wire::msg::is_webhook_user;
use sc_chat::{ConvId, GoneEvent, MessageBody, MessagesEvent, Seq, SyncEvent, SystemKind};

use super::ChatLoad;
use crate::chat::Chat;
use crate::conv::{avatar_media, note_webhook_media};

impl Chat {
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
                let turn = self.state().threads.get(&conv).map(|thread| thread.opened);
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
}
