mod jump;
mod lifecycle;
mod live;
mod load;
mod publish;
mod view;
mod window;

use std::collections::HashMap;

use sc_chat::outbox::OutboxEntry;
use sc_chat::{ClientId, ConversationSummary, Invite, Member, Message, PeerMark, Seq};

use crate::compose::Compose;

pub use view::{ChatBanner, ChatLoad, ChatThread};
pub(crate) use window::Window;

pub(crate) const THREADS_MAX: usize = 8;
pub(crate) const PAGE: u32 = 50;
pub(crate) const JUMP_PAGES: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Change {
    React { emoji: String, on: bool },
    Pin { on: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Overlay {
    pub(crate) item: ClientId,
    pub(crate) target: Seq,
    pub(crate) change: Change,
}

pub(crate) struct Thread {
    pub(crate) members_rev: u64,
    pub(crate) opened: u64,
    pub(crate) load: ChatLoad,
    pub(crate) summary: Option<ConversationSummary>,
    pub(crate) window: Window,
    pub(crate) loading_before: bool,
    pub(crate) loading_after: bool,
    pub(crate) marks: Vec<PeerMark>,
    pub(crate) pins: Vec<Seq>,
    pub(crate) unread_after: Option<Seq>,
    pub(crate) unread_count: u32,
    pub(crate) read: Seq,
    pub(crate) pending_seen: Option<Seq>,
    pub(crate) anchor: Option<ClientId>,
    pub(crate) outbox: Vec<OutboxEntry>,
    pub(crate) overlay: Vec<Overlay>,
    pub(crate) stamp: u64,
    pub(crate) quoted: HashMap<Seq, Message>,
    pub(crate) members: Vec<Member>,
    pub(crate) invites: Vec<Invite>,
    pub(crate) compose: Compose,
}

impl Thread {
    pub(crate) fn new(opened: u64) -> Self {
        Self {
            members_rev: 0,
            opened,
            load: ChatLoad::Loading,
            summary: None,
            window: Window::default(),
            loading_before: false,
            loading_after: false,
            marks: Vec::new(),
            pins: Vec::new(),
            unread_after: None,
            unread_count: 0,
            read: 0,
            pending_seen: None,
            anchor: None,
            outbox: Vec::new(),
            overlay: Vec::new(),
            stamp: 0,
            quoted: HashMap::new(),
            members: Vec::new(),
            invites: Vec::new(),
            compose: Compose::default(),
        }
    }

    pub(crate) fn note_pending_seen(&mut self, seq: Seq) {
        if seq > self.read {
            self.pending_seen = Some(self.pending_seen.map_or(seq, |prev| prev.max(seq)));
        }
    }

    pub(crate) fn clear_unread(&mut self) -> bool {
        if self.unread_after.is_none() && self.unread_count == 0 {
            return false;
        }
        self.unread_after = None;
        self.unread_count = 0;
        true
    }

    pub(crate) fn caught_up(&self) -> bool {
        if self.window.more_after {
            return false;
        }
        let summary_ok = self
            .summary
            .as_ref()
            .is_none_or(|summary| summary.unread == 0 || self.read >= summary.last_seq);
        let window_ok = self
            .window
            .newest()
            .is_none_or(|newest| self.read >= newest);
        summary_ok && window_ok
    }

    pub(crate) fn quote(&self, seq: Seq) -> Option<&Message> {
        self.window.by_seq(seq).or_else(|| self.quoted.get(&seq))
    }

    pub(crate) fn missing_quotes(&self) -> Vec<Seq> {
        let mut missing: Vec<Seq> = self
            .window
            .messages
            .iter()
            .filter_map(|message| message.reply_to)
            .filter(|seq| self.quote(*seq).is_none())
            .collect();
        missing.sort_unstable();
        missing.dedup();
        missing
    }

    pub(crate) fn shown(&self, message: &Message) -> Message {
        let Some(seq) = message.seq else {
            return message.clone();
        };
        let mut shown = message.clone();
        for overlay in self.overlay.iter().filter(|overlay| overlay.target == seq) {
            match &overlay.change {
                Change::Pin { on } => shown.pinned = *on,
                Change::React { emoji, on } => react(&mut shown, emoji, *on),
            }
        }
        shown
    }

    pub(crate) fn shown_pins(&self) -> Vec<Seq> {
        let mut pins = self.pins.clone();
        for overlay in &self.overlay {
            if let Change::Pin { on } = overlay.change {
                pins.retain(|seq| *seq != overlay.target);
                if on {
                    pins.push(overlay.target);
                }
            }
        }
        pins.sort_unstable();
        pins
    }
}

fn react(message: &mut Message, emoji: &str, on: bool) {
    let found = message
        .reactions
        .iter()
        .position(|group| group.emoji == emoji);
    match (found, on) {
        (Some(at), true) if !message.reactions[at].mine => {
            message.reactions[at].count += 1;
            message.reactions[at].mine = true;
        }
        (None, true) => message.reactions.push(sc_chat::ReactionGroup {
            emoji: emoji.to_owned(),
            count: 1,
            mine: true,
        }),
        (Some(at), false) if message.reactions[at].mine => {
            let group = &mut message.reactions[at];
            group.count = group.count.saturating_sub(1);
            group.mine = false;
            if group.count == 0 {
                message.reactions.remove(at);
            }
        }
        _ => {}
    }
}
