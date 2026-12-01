use sc_chat::{ClientId, Message, MessageBody, Seq};

pub(crate) const WINDOW_MAX: usize = 300;

#[derive(Debug, Default)]
pub(crate) struct Window {
    pub(crate) messages: Vec<Message>,
    pub(crate) more_before: bool,
    pub(crate) more_after: bool,
}

impl Window {
    pub(crate) fn find(&self, client_id: ClientId) -> Option<&Message> {
        self.messages
            .iter()
            .find(|message| message.client_id == client_id)
    }

    pub(crate) fn find_mut(&mut self, client_id: ClientId) -> Option<&mut Message> {
        self.messages
            .iter_mut()
            .find(|message| message.client_id == client_id)
    }

    pub(crate) fn by_seq(&self, seq: Seq) -> Option<&Message> {
        self.messages
            .iter()
            .find(|message| message.seq == Some(seq))
    }

    pub(crate) fn oldest(&self) -> Option<Seq> {
        self.messages.iter().filter_map(posted).min()
    }

    pub(crate) fn newest(&self) -> Option<Seq> {
        self.messages.iter().filter_map(posted).max()
    }

    pub(crate) fn absorb_live(&mut self, incoming: Vec<Message>) {
        for message in incoming {
            if let Some(known) = self.find_mut(message.client_id) {
                *known = message;
            } else if self.fits(&message) {
                self.drop_seq(message.seq);
                self.messages.push(message);
            }
        }
        order(&mut self.messages);
        self.trim(false);
    }

    pub(crate) fn absorb_page(&mut self, page: Vec<Message>) {
        for message in page {
            let known = self.find(message.client_id).is_some()
                || posted(&message).is_some_and(|seq| self.by_seq(seq).is_some());
            if !known {
                self.messages.push(message);
            }
        }
        order(&mut self.messages);
    }

    pub(crate) fn keep_from(&mut self, floor: Seq) {
        self.messages
            .retain(|message| posted(message).is_none_or(|seq| seq >= floor));
        self.more_before = true;
    }

    pub(crate) fn remove(&mut self, client_id: ClientId) -> bool {
        let before = self.messages.len();
        self.messages
            .retain(|message| message.client_id != client_id);
        self.messages.len() != before
    }

    pub(crate) fn remove_seqs(&mut self, seqs: &[Seq]) -> bool {
        let before = self.messages.len();
        self.messages
            .retain(|message| !message.seq.is_some_and(|seq| seqs.contains(&seq)));
        self.messages.len() != before
    }

    pub(crate) fn trim(&mut self, newest: bool) {
        let over = self.messages.len().saturating_sub(WINDOW_MAX);
        if over == 0 {
            return;
        }
        if newest {
            self.messages.truncate(self.messages.len() - over);
            self.more_after = true;
        } else {
            self.messages.drain(..over);
            self.more_before = true;
        }
    }

    pub(crate) fn center(&mut self, client_id: ClientId) {
        let Some(at) = self
            .messages
            .iter()
            .position(|message| message.client_id == client_id)
        else {
            return;
        };
        let from = at.saturating_sub(WINDOW_MAX / 2);
        let to = (from + WINDOW_MAX).min(self.messages.len());
        if to < self.messages.len() {
            self.messages.truncate(to);
            self.more_after = true;
        }
        if from > 0 {
            self.messages.drain(..from);
            self.more_before = true;
        }
    }

    pub(crate) fn mark_deleted(&mut self, client_id: ClientId) {
        if let Some(message) = self.find_mut(client_id) {
            message.body = MessageBody::Deleted;
            message.embeds.clear();
            message.attachments.clear();
            message.reactions.clear();
            message.pinned = false;
        }
    }

    fn fits(&self, message: &Message) -> bool {
        let Some(seq) = posted(message) else {
            return !self.more_after;
        };
        if self.more_after && self.newest().is_none_or(|newest| seq > newest) {
            return false;
        }
        !(self.more_before && self.oldest().is_some_and(|oldest| seq < oldest))
    }

    fn drop_seq(&mut self, seq: Option<Seq>) {
        if let Some(seq) = seq.filter(|seq| *seq > 0) {
            self.messages.retain(|message| message.seq != Some(seq));
        }
    }
}

pub(crate) fn posted(message: &Message) -> Option<Seq> {
    message.seq.filter(|seq| *seq > 0)
}

pub(crate) fn order(messages: &mut Vec<Message>) {
    let all = std::mem::take(messages);
    let (mut sent, rest): (Vec<Message>, Vec<Message>) = all
        .into_iter()
        .partition(|message| posted(message).is_some());
    let (mut local, mut pending): (Vec<Message>, Vec<Message>) =
        rest.into_iter().partition(|message| message.seq.is_some());
    sent.sort_by_key(|message| message.seq);
    local.sort_by_key(|message| (message.ts, message.seq));
    pending.sort_by_key(|message| (message.ts, message.client_id));
    let mut local = local.into_iter().peekable();
    for message in sent {
        while let Some(early) = local.next_if(|early| early.ts < message.ts) {
            messages.push(early);
        }
        messages.push(message);
    }
    messages.extend(local);
    messages.extend(pending);
}
