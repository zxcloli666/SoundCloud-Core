use sc_chat::{ChatResult, ConvId, GoneEvent, HistoryQuery, Message, Seq};

use crate::chat::{Chat, State};
pub(crate) use crate::gallery_types::Gallery;
pub use crate::gallery_types::{ChatGallery, ChatGalleryItem};
use crate::gallery_types::{apply_gallery_live, gallery_item};

pub(crate) const GALLERY_PAGE: usize = 60;
const HISTORY_PAGE: u32 = 200;
const REACH_PAGES: u32 = 4;

struct Found {
    messages: Vec<Message>,
    cursor: Option<Seq>,
    floor: Option<Seq>,
    more: bool,
}

impl Chat {
    pub(crate) async fn gallery_open(&self, conv: ConvId) {
        {
            let mut state = self.state();
            state.opened += 1;
            let turn = state.opened;
            state.galleries.insert(
                conv,
                Gallery {
                    view: ChatGallery {
                        more: true,
                        ..ChatGallery::default()
                    },
                    turn,
                    ..Gallery::default()
                },
            );
            self.publish_gallery(&state, conv);
        }
        self.gallery_more(conv).await;
    }

    pub(crate) async fn gallery_more(&self, conv: ConvId) {
        let (cursor, floor, turn) = {
            let mut state = self.state();
            let Some(gallery) = state.galleries.get_mut(&conv) else {
                return;
            };
            if gallery.view.loading || !gallery.view.more {
                return;
            }
            if !gallery.loaded {
                gallery.pending.clear();
            }
            gallery.view.loading = true;
            gallery.view.error = None;
            gallery.view.stalled = false;
            let asked = (gallery.cursor, gallery.floor, gallery.turn);
            self.publish_gallery(&state, conv);
            asked
        };
        let found = self.gallery_page(conv, cursor, floor).await;
        let mut guard = self.state();
        let state = &mut *guard;
        let Some(gallery) = state.galleries.get_mut(&conv).filter(|g| g.turn == turn) else {
            return;
        };
        let gone = gallery.finish_page();
        let found = match found {
            Ok(found) => found,
            Err(error) => {
                gallery.pending.clear();
                gallery.view.error = Some(error);
                self.publish_gallery(state, conv);
                return;
            }
        };
        let had_before = gallery.view.items.len();
        gallery.cursor = found.cursor.or(gallery.cursor);
        gallery.floor = found.floor.or(gallery.floor);
        gallery.view.more = found.more;
        gallery.view.error = None;
        gallery.top = gallery
            .top
            .max(found.messages.first().and_then(|message| message.seq));
        let mut attachments = Vec::new();
        for message in &found.messages {
            let Some(seq) = message.seq else {
                continue;
            };
            if gone.contains(&seq) {
                continue;
            }
            let count = message.attachments.len() as u32;
            for (pos, attachment) in message.attachments.iter().enumerate() {
                if !gallery
                    .seen
                    .insert((message.client_id, attachment.media_id))
                {
                    continue;
                }
                gallery.view.ids.push(attachment.media_id);
                gallery.view.items.push(gallery_item(
                    conv, message, seq, pos as u32, count, attachment,
                ));
                attachments.push(attachment.clone());
            }
        }
        gallery.view.stalled =
            gallery.loaded && gallery.view.more && gallery.view.items.len() == had_before;
        if !gallery.loaded {
            gallery.loaded = true;
            gallery.view.loaded = true;
            for mut batch in std::mem::take(&mut gallery.pending) {
                batch.retain(|m| m.seq.is_none_or(|seq| !gone.contains(&seq)));
                attachments.extend(apply_gallery_live(conv, gallery, &batch));
            }
        }
        self.publish_pictures(state, conv, &attachments);
        self.publish_gallery(state, conv);
    }

    async fn gallery_page(
        &self,
        conv: ConvId,
        mut cursor: Option<Seq>,
        mut floor: Option<Seq>,
    ) -> ChatResult<Found> {
        let runtime = &self.0.runtime;
        let mut messages: Vec<Message> = Vec::new();
        let mut reach = 0;
        loop {
            let want = (GALLERY_PAGE - messages.len()) as u32;
            let page = runtime.images_before(conv, cursor, want).await?;
            let mut got = page.messages;
            got.sort_by_key(|message| std::cmp::Reverse(message.seq));
            cursor = got.last().and_then(|message| message.seq).or(cursor);
            messages.extend(got);
            if page.more || messages.len() >= GALLERY_PAGE || reach == REACH_PAGES {
                return Ok(Found {
                    messages,
                    cursor,
                    floor,
                    more: true,
                });
            }
            let query = HistoryQuery {
                before: floor.or(cursor),
                after: None,
                limit: HISTORY_PAGE,
            };
            let history = runtime.history(conv, query).await?;
            let lowest = history.messages.iter().filter_map(|m| m.seq).min();
            if lowest.is_none() || (floor.is_some() && lowest >= floor) {
                return Ok(Found {
                    messages,
                    cursor,
                    floor,
                    more: false,
                });
            }
            floor = lowest;
            reach += 1;
            if !history.more {
                let want = (GALLERY_PAGE - messages.len()) as u32;
                let tail = runtime.images_before(conv, cursor, want).await?;
                let mut got = tail.messages;
                got.sort_by_key(|message| std::cmp::Reverse(message.seq));
                cursor = got.last().and_then(|message| message.seq).or(cursor);
                messages.extend(got);
                return Ok(Found {
                    messages,
                    cursor,
                    floor,
                    more: tail.more,
                });
            }
        }
    }

    pub(crate) fn gallery_live(&self, conv: ConvId, messages: &[Message]) {
        let mut guard = self.state();
        let state = &mut *guard;
        let Some(gallery) = state.galleries.get_mut(&conv) else {
            return;
        };
        if !gallery.loaded {
            if gallery.view.loading {
                gallery.pending.push(messages.to_vec());
            }
            return;
        }
        let attachments = apply_gallery_live(conv, gallery, messages);
        if attachments.is_empty() {
            return;
        }
        self.publish_pictures(state, conv, &attachments);
        self.publish_gallery(state, conv);
    }

    pub(crate) fn gallery_gone(&self, gone: &GoneEvent) {
        let mut guard = self.state();
        let state = &mut *guard;
        let mut touched = Vec::new();
        for conv in &gone.conversations {
            if state.galleries.remove(conv).is_some() {
                self.0.slices.galleries.remove(&conv.to_string());
                self.drop_pictures(state, *conv);
            }
        }
        for msg in &gone.messages {
            let Some(gallery) = state.galleries.get_mut(&msg.conversation_id) else {
                continue;
            };
            gallery.note_gone(msg.seq);
            let before = gallery.view.items.len();
            gallery.view.items.retain(|item| item.seq != msg.seq);
            if gallery.view.items.len() != before {
                gallery.view.ids = gallery.view.items.iter().map(|i| i.id).collect();
                gallery.seen = gallery
                    .view
                    .items
                    .iter()
                    .map(|i| (i.client_id, i.id))
                    .collect();
                touched.push(msg.conversation_id);
            }
        }
        touched.sort_unstable();
        touched.dedup();
        for conv in touched {
            self.publish_gallery(state, conv);
        }
    }

    pub(crate) fn gallery_close(&self, conv: ConvId) {
        let mut state = self.state();
        if state.galleries.remove(&conv).is_none() {
            return;
        }
        self.0.slices.galleries.remove(&conv.to_string());
        self.drop_pictures(&mut state, conv);
    }

    pub(crate) fn publish_gallery_for(&self, conv: ConvId) {
        let state = self.state();
        self.publish_gallery(&state, conv);
    }

    fn publish_gallery(&self, state: &State, conv: ConvId) {
        if !self.drawing() {
            return;
        }
        let Some(gallery) = state.galleries.get(&conv) else {
            return;
        };
        let family = &self.0.slices.galleries;
        let key = conv.to_string();
        if family
            .read(&key, |current| *current != gallery.view)
            .unwrap_or(true)
        {
            family.set(&key, gallery.view.clone());
        }
    }
}
