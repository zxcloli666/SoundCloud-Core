use std::collections::{BTreeSet, HashSet};

use chrono::{Local, TimeZone};
use sc_chat::{
    ClientId, ConversationKind, MemberState, Message, MessageAttachment, MessageBody, Millis, Seq,
    SystemKind, UserId, is_star_chat,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use super::Thread;
use crate::actions::{can_pin, can_set_timer, has_timer, is_public_staff};
use crate::message::{ChatMsg, Peers, Place};

const GROUP_GAP_MS: Millis = 5 * 60_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatLoad {
    #[default]
    Loading,
    Ready,
    Failed,
    Gone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatBanner {
    Request,
    Banned,
    NotMember,
    Blocked,
    HistoryLocked,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatThread {
    pub load: ChatLoad,
    pub rows: Vec<String>,
    pub more_before: bool,
    pub more_after: bool,
    pub loading_before: bool,
    pub loading_after: bool,
    pub pins: Vec<Seq>,
    pub read_seq: Seq,
    pub delivered_seq: Seq,
    pub first_unread: Option<Seq>,
    pub unread_count: u32,
    pub anchor: Option<ClientId>,
    pub banner: Option<ChatBanner>,
    pub ttl: Option<u32>,
    pub can_pin: bool,
    pub has_timer: bool,
    pub can_set_timer: bool,
    pub is_public_staff: bool,
    pub room_moderator: bool,
    pub member_state: Option<MemberState>,
}

pub(crate) struct Built {
    pub(crate) thread: ChatThread,
    pub(crate) msgs: Vec<(ClientId, ChatMsg)>,
    pub(crate) media: Vec<MessageAttachment>,
    pub(crate) webhook_avatars: Vec<Uuid>,
}

impl Thread {
    pub(crate) fn build(
        &self,
        me: Option<&str>,
        blocked: &BTreeSet<UserId>,
        room_moderator: bool,
    ) -> Built {
        let peers = self.peers(me);
        let shown: Vec<Message> = self
            .window
            .messages
            .iter()
            .filter(|message| !delete_marker(message))
            .map(|message| self.shown(message))
            .collect();
        let (rows, places, first_unread) = self.rows(&shown);
        let msgs = shown
            .iter()
            .zip(places)
            .map(|(message, place)| {
                let quoted = message.reply_to.and_then(|seq| self.quote(seq));
                let view = ChatMsg::of(message, quoted, &peers, place, &self.outbox);
                (message.client_id, view)
            })
            .collect();
        let media = shown
            .iter()
            .flat_map(|message| message.attachments.iter().cloned())
            .collect();
        let webhook_avatars = shown
            .iter()
            .filter_map(|message| {
                message
                    .webhook
                    .as_ref()
                    .and_then(|webhook| webhook.avatar.as_ref())
                    .map(|avatar| avatar.media_id)
            })
            .collect();
        let thread = ChatThread {
            load: self.load,
            rows,
            more_before: self.window.more_before,
            more_after: self.window.more_after,
            loading_before: self.loading_before,
            loading_after: self.loading_after,
            pins: self.shown_pins(),
            read_seq: peers.read,
            delivered_seq: peers.delivered,
            first_unread,
            unread_count: self.unread_count,
            anchor: self.anchor,
            banner: self.banner(blocked),
            ttl: self
                .summary
                .as_ref()
                .filter(|summary| !is_star_chat(summary.id))
                .and_then(|summary| summary.ttl_s),
            can_pin: self
                .summary
                .as_ref()
                .is_some_and(|summary| can_pin(summary, room_moderator)),
            has_timer: self.summary.as_ref().is_some_and(has_timer),
            can_set_timer: self.summary.as_ref().is_some_and(can_set_timer),
            is_public_staff: self.summary.as_ref().is_some_and(is_public_staff),
            room_moderator,
            member_state: self.summary.as_ref().map(|summary| summary.state),
        };
        Built {
            thread,
            msgs,
            media,
            webhook_avatars,
        }
    }

    fn peers(&self, me: Option<&str>) -> Peers {
        let mut peers = Peers {
            read: 0,
            delivered: 0,
        };
        for mark in self.marks.iter().filter(|mark| Some(&*mark.user_id) != me) {
            peers.read = peers.read.max(mark.read_seq);
            peers.delivered = peers.delivered.max(mark.delivered_seq).max(mark.read_seq);
        }
        peers
    }

    fn rows(&self, shown: &[Message]) -> (Vec<String>, Vec<Place>, Option<Seq>) {
        let mut rows = Vec::with_capacity(shown.len() + 4);
        let mut places: Vec<Place> = Vec::with_capacity(shown.len());
        let mut days = HashSet::new();
        let mut unread_placed = self.unread_after.is_none();
        let mut first_unread = None;
        let mut prev: Option<(&Message, String)> = None;
        for message in shown {
            let day = day_of(message.ts);
            let mut broken = prev
                .as_ref()
                .is_none_or(|(before, before_day)| !joins(before, message, before_day == &day));
            if prev
                .as_ref()
                .is_none_or(|(_, before_day)| *before_day != day)
                && days.insert(day.clone())
            {
                rows.push(format!("day:{day}"));
                broken = true;
            }
            if !unread_placed && self.starts_unread(message) {
                rows.push("unread".to_owned());
                first_unread = message.seq;
                unread_placed = true;
                broken = true;
            }
            if broken && let Some(last) = places.last_mut() {
                last.last = true;
            }
            rows.push(format!("msg:{}", message.client_id));
            places.push(Place {
                first: broken || system(message),
                last: system(message),
            });
            prev = Some((message, day));
        }
        if let Some(last) = places.last_mut() {
            last.last = true;
        }
        (rows, places, first_unread)
    }

    fn starts_unread(&self, message: &Message) -> bool {
        let after = self.unread_after.unwrap_or(Seq::MAX);
        !message.mine && message.seq.is_some_and(|seq| seq > after)
    }

    fn banner(&self, blocked: &BTreeSet<UserId>) -> Option<ChatBanner> {
        let summary = self.summary.as_ref()?;
        if summary.state == MemberState::Invited {
            return Some(ChatBanner::Request);
        }
        if summary.state == MemberState::Banned {
            return Some(ChatBanner::Banned);
        }
        if summary.state != MemberState::Active {
            return Some(ChatBanner::NotMember);
        }
        let peer_blocked = summary.kind == ConversationKind::Direct
            && summary
                .peer
                .as_ref()
                .is_some_and(|peer| blocked.contains(&peer.id));
        if peer_blocked {
            return Some(ChatBanner::Blocked);
        }
        summary.history_locked.then_some(ChatBanner::HistoryLocked)
    }
}

fn joins(before: &Message, message: &Message, same_day: bool) -> bool {
    !system(before)
        && !system(message)
        && before.sender == message.sender
        && webhook_identity(before) == webhook_identity(message)
        && before.mine == message.mine
        && same_day
        && message.ts - before.ts < GROUP_GAP_MS
}

fn webhook_identity(message: &Message) -> Option<(&str, &str, Option<Uuid>)> {
    message.webhook.as_ref().map(|webhook| {
        (
            webhook.name.as_str(),
            webhook.source.as_str(),
            webhook.avatar.as_ref().map(|avatar| avatar.media_id),
        )
    })
}

fn system(message: &Message) -> bool {
    matches!(message.body, MessageBody::System(_))
}

fn delete_marker(message: &Message) -> bool {
    matches!(&message.body, MessageBody::System(event) if event.kind == SystemKind::Deleted)
}

pub(crate) fn day_of(ts: Millis) -> String {
    Local
        .timestamp_millis_opt(ts)
        .single()
        .map(|at| at.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}
