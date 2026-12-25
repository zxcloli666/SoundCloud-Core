use std::collections::HashSet;

use sc_chat::{ChatError, ClientId, ConvId, Message, MessageAttachment, Millis, Seq, UserId};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

#[derive(Debug, Default)]
pub(crate) struct Gallery {
    pub(crate) view: ChatGallery,
    pub(crate) seen: HashSet<(ClientId, Uuid)>,
    pub(crate) cursor: Option<Seq>,
    pub(crate) floor: Option<Seq>,
    pub(crate) top: Option<Seq>,
    pub(crate) loaded: bool,
    pub(crate) pending: Vec<Vec<Message>>,
    pub(crate) pending_gone: HashSet<Seq>,
    pub(crate) turn: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatGalleryItem {
    pub id: Uuid,
    pub conv: ConvId,
    pub client_id: ClientId,
    pub seq: Seq,
    pub author: UserId,
    pub webhook_name: Option<String>,
    pub at: Millis,
    pub position: u32,
    pub count: u32,
    pub width: u32,
    pub height: u32,
    pub motion: bool,
    pub size: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatGallery {
    pub ids: Vec<Uuid>,
    pub items: Vec<ChatGalleryItem>,
    pub more: bool,
    pub loading: bool,
    pub loaded: bool,
    pub stalled: bool,
    pub error: Option<ChatError>,
}

pub(crate) fn gallery_item(
    conv: ConvId,
    message: &Message,
    seq: Seq,
    position: u32,
    count: u32,
    attachment: &MessageAttachment,
) -> ChatGalleryItem {
    ChatGalleryItem {
        id: attachment.media_id,
        conv,
        client_id: message.client_id,
        seq,
        author: message.sender.clone(),
        webhook_name: message.webhook.as_ref().map(|webhook| webhook.name.clone()),
        at: message.ts,
        position,
        count,
        width: attachment.w,
        height: attachment.h,
        motion: attachment.motion,
        size: attachment.size,
    }
}

pub(crate) fn apply_gallery_live(
    conv: ConvId,
    gallery: &mut Gallery,
    messages: &[Message],
) -> Vec<MessageAttachment> {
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
    let mut attachments = Vec::new();
    let mut new_ids = Vec::new();
    let mut new_items = Vec::new();
    for message in fresh {
        let Some(seq) = message.seq else {
            continue;
        };
        let count = message.attachments.len() as u32;
        for (pos, attachment) in message.attachments.iter().enumerate() {
            if !gallery
                .seen
                .insert((message.client_id, attachment.media_id))
            {
                continue;
            }
            new_ids.push(attachment.media_id);
            new_items.push(gallery_item(
                conv, message, seq, pos as u32, count, attachment,
            ));
            attachments.push(attachment.clone());
        }
    }
    gallery.view.ids.splice(0..0, new_ids);
    gallery.view.items.splice(0..0, new_items);
    attachments
}

impl Gallery {
    pub(crate) fn note_gone(&mut self, seq: Seq) {
        if self.view.loading {
            self.pending_gone.insert(seq);
        }
    }

    pub(crate) fn finish_page(&mut self) -> HashSet<Seq> {
        self.view.loading = false;
        std::mem::take(&mut self.pending_gone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deletions_are_recorded_only_for_the_in_flight_page() {
        let mut gallery = Gallery::default();
        gallery.note_gone(1);
        gallery.view.loading = true;
        gallery.note_gone(2);
        gallery.note_gone(2);
        let gone = gallery.finish_page();
        assert_eq!(gone, HashSet::from([2]));
        assert!(!gallery.view.loading);
        assert!(gallery.finish_page().is_empty());
    }
}
