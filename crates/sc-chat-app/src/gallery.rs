use std::collections::HashSet;

use sc_chat::{ChatResult, ConvId, HistoryQuery, Message, Seq};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::chat::{Chat, State};

pub(crate) const GALLERY_PAGE: usize = 60;
const HISTORY_PAGE: u32 = 200;
const REACH_PAGES: u32 = 4;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatGallery {
    pub ids: Vec<Uuid>,
    pub more: bool,
    pub loading: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Gallery {
    view: ChatGallery,
    seen: HashSet<Uuid>,
    cursor: Option<Seq>,
    top: Option<Seq>,
    loaded: bool,
    pending: Vec<Vec<Message>>,
    turn: u64,
}

struct Found {
    messages: Vec<Message>,
    cursor: Option<Seq>,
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
        let (cursor, turn) = {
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
            let asked = (gallery.cursor, gallery.turn);
            self.publish_gallery(&state, conv);
            asked
        };
        let found = self.gallery_page(conv, cursor).await;
        let mut guard = self.state();
        let state = &mut *guard;
        let Some(gallery) = state.galleries.get_mut(&conv).filter(|g| g.turn == turn) else {
            return;
        };
        gallery.view.loading = false;
        let Ok(found) = found else {
            gallery.pending.clear();
            self.publish_gallery(state, conv);
            return;
        };
        gallery.cursor = found.cursor.or(gallery.cursor);
        gallery.view.more = found.more;
        gallery.top = gallery
            .top
            .max(found.messages.first().and_then(|message| message.seq));
        let mut attachments: Vec<_> = found
            .messages
            .iter()
            .flat_map(|message| message.attachments.iter().cloned())
            .filter(|attachment| gallery.seen.insert(attachment.media_id))
            .collect();
        gallery
            .view
            .ids
            .extend(attachments.iter().map(|attachment| attachment.media_id));
        if !gallery.loaded {
            gallery.loaded = true;
            for batch in std::mem::take(&mut gallery.pending) {
                attachments.extend(apply_gallery_live(gallery, &batch));
            }
        }
        self.publish_pictures(state, conv, &attachments);
        self.publish_gallery(state, conv);
    }

    async fn gallery_page(&self, conv: ConvId, mut cursor: Option<Seq>) -> ChatResult<Found> {
        let runtime = &self.0.runtime;
        let mut messages: Vec<Message> = Vec::new();
        let mut floor = cursor;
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
                    more: true,
                });
            }
            let query = HistoryQuery {
                before: floor,
                after: None,
                limit: HISTORY_PAGE,
            };
            let history = runtime.history(conv, query).await?;
            let lowest = history.messages.iter().filter_map(|m| m.seq).min();
            if lowest.is_none() || (floor.is_some() && lowest >= floor) {
                return Ok(Found {
                    messages,
                    cursor,
                    more: false,
                });
            }
            floor = lowest;
            reach += 1;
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
        let attachments = apply_gallery_live(gallery, messages);
        if attachments.is_empty() {
            return;
        }
        self.publish_pictures(state, conv, &attachments);
        self.publish_gallery(state, conv);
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

fn apply_gallery_live(
    gallery: &mut Gallery,
    messages: &[Message],
) -> Vec<sc_chat::MessageAttachment> {
    let top = gallery.top;
    let mut fresh: Vec<&Message> = messages
        .iter()
        .filter(|message| !message.attachments.is_empty() && !message.local_only)
        .filter(|message| {
            message
                .seq
                .is_some_and(|seq| top.is_none_or(|top| seq > top))
        })
        .collect();
    if fresh.is_empty() {
        return Vec::new();
    }
    fresh.sort_by_key(|message| std::cmp::Reverse(message.seq));
    gallery.top = gallery.top.max(fresh[0].seq);
    let attachments: Vec<_> = fresh
        .iter()
        .flat_map(|message| message.attachments.iter().cloned())
        .filter(|attachment| gallery.seen.insert(attachment.media_id))
        .collect();
    let ids: Vec<Uuid> = attachments.iter().map(|a| a.media_id).collect();
    gallery.view.ids.splice(0..0, ids);
    attachments
}
