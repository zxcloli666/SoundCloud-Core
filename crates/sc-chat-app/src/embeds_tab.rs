use std::collections::{HashMap, HashSet};

use sc_chat::{ConvId, EmbedHit, EmbedKind, EmbedsQuery, GoneEvent, Message, MessageBody, Seq};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::chat::{Chat, State};

pub(crate) const EMBEDS_PAGE: u32 = 30;
const TAB_KINDS: [EmbedKind; 2] = [EmbedKind::Track, EmbedKind::Playlist];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatEmbeds {
    pub items: Vec<EmbedHit>,
    pub more: bool,
    pub loading: bool,
    pub failed: bool,
}

#[derive(Debug, Default)]
pub(crate) struct EmbedTab {
    view: ChatEmbeds,
    seen: HashSet<(Seq, u32)>,
    cursor: Option<(Seq, u32)>,
    top: Option<Seq>,
    loaded: bool,
    pending: Vec<Vec<Message>>,
    pending_gone: HashSet<Seq>,
    turn: u64,
}

fn is_tab_embed(kind: EmbedKind) -> bool {
    TAB_KINDS.contains(&kind)
}

impl Chat {
    pub(crate) async fn embeds_open(&self, conv: ConvId) {
        {
            let mut state = self.state();
            state.opened += 1;
            let turn = state.opened;
            state.embed_tabs.insert(
                conv,
                EmbedTab {
                    view: ChatEmbeds {
                        more: true,
                        ..ChatEmbeds::default()
                    },
                    turn,
                    ..EmbedTab::default()
                },
            );
            self.publish_embeds(&state, conv);
        }
        self.embeds_more(conv).await;
    }

    pub(crate) async fn embeds_more(&self, conv: ConvId) {
        let (cursor, turn) = {
            let mut state = self.state();
            let Some(tab) = state.embed_tabs.get_mut(&conv) else {
                return;
            };
            if tab.view.loading || !tab.view.more {
                return;
            }
            if !tab.loaded {
                tab.pending.clear();
                tab.pending_gone.clear();
            }
            tab.view.loading = true;
            tab.view.failed = false;
            let asked = (tab.cursor, tab.turn);
            self.publish_embeds(&state, conv);
            asked
        };
        let query = EmbedsQuery {
            kinds: TAB_KINDS.to_vec(),
            before: cursor.map(|(seq, _)| seq),
            before_position: cursor.map(|(_, pos)| pos),
            limit: EMBEDS_PAGE,
        };
        let found = self.0.runtime.embeds(conv, query).await;
        let mut guard = self.state();
        let state = &mut *guard;
        let Some(tab) = state.embed_tabs.get_mut(&conv).filter(|t| t.turn == turn) else {
            return;
        };
        tab.view.loading = false;
        let Ok(page) = found else {
            tab.pending.clear();
            tab.pending_gone.clear();
            if tab.view.items.is_empty() {
                tab.view.failed = true;
            }
            self.publish_embeds(state, conv);
            return;
        };
        tab.view.failed = false;
        tab.cursor = page
            .items
            .last()
            .map(|hit| (hit.seq, hit.position))
            .or(tab.cursor);
        tab.view.more = page.more;
        tab.top = tab.top.max(page.items.first().map(|hit| hit.seq));
        for hit in page.items {
            if tab.seen.insert((hit.seq, hit.position)) {
                tab.view.items.push(hit);
            }
        }
        if !tab.loaded {
            tab.loaded = true;
            for batch in std::mem::take(&mut tab.pending) {
                apply_embeds_live(tab, &batch);
            }
            let gone = std::mem::take(&mut tab.pending_gone);
            if !gone.is_empty() {
                tab.view.items.retain(|hit| !gone.contains(&hit.seq));
                tab.seen.retain(|(seq, _)| !gone.contains(seq));
            }
        }
        self.publish_embeds(state, conv);
    }

    pub(crate) fn embeds_live(&self, conv: ConvId, messages: &[Message]) {
        let mut guard = self.state();
        let state = &mut *guard;
        let Some(tab) = state.embed_tabs.get_mut(&conv) else {
            return;
        };
        if !tab.loaded {
            if tab.view.loading {
                tab.pending.push(messages.to_vec());
            }
            return;
        }
        if apply_embeds_live(tab, messages) {
            self.publish_embeds(state, conv);
        }
    }

    pub(crate) fn embeds_gone(&self, gone: &GoneEvent) {
        let mut guard = self.state();
        let state = &mut *guard;
        for conv in &gone.conversations {
            if state.embed_tabs.remove(conv).is_some() {
                self.0.slices.embed_tabs.remove(&conv.to_string());
            }
        }
        let mut by_conv: HashMap<ConvId, HashSet<Seq>> = HashMap::new();
        for message in &gone.messages {
            by_conv
                .entry(message.conversation_id)
                .or_default()
                .insert(message.seq);
        }
        for (conv, seqs) in by_conv {
            let Some(tab) = state.embed_tabs.get_mut(&conv) else {
                continue;
            };
            if !tab.loaded {
                if tab.view.loading {
                    tab.pending_gone.extend(seqs);
                }
                continue;
            }
            let before = tab.view.items.len();
            tab.view.items.retain(|hit| !seqs.contains(&hit.seq));
            tab.seen.retain(|(seq, _)| !seqs.contains(seq));
            if tab.view.items.len() != before {
                self.publish_embeds(state, conv);
            }
        }
    }

    pub(crate) fn embeds_close(&self, conv: ConvId) {
        let mut state = self.state();
        if state.embed_tabs.remove(&conv).is_none() {
            return;
        }
        self.0.slices.embed_tabs.remove(&conv.to_string());
    }

    pub(crate) fn publish_embeds_for(&self, conv: ConvId) {
        let state = self.state();
        self.publish_embeds(&state, conv);
    }

    fn publish_embeds(&self, state: &State, conv: ConvId) {
        if !self.drawing() {
            return;
        }
        let Some(tab) = state.embed_tabs.get(&conv) else {
            return;
        };
        let family = &self.0.slices.embed_tabs;
        let key = conv.to_string();
        if family
            .read(&key, |current| *current != tab.view)
            .unwrap_or(true)
        {
            family.set(&key, tab.view.clone());
        }
    }
}

fn apply_embeds_live(tab: &mut EmbedTab, messages: &[Message]) -> bool {
    let mut changed = false;
    for message in messages {
        if message.body == MessageBody::Deleted
            && let Some(seq) = message.seq
        {
            let before = tab.view.items.len();
            tab.view.items.retain(|hit| hit.seq != seq);
            tab.seen.retain(|(seen_seq, _)| *seen_seq != seq);
            changed |= tab.view.items.len() != before;
        }
    }
    let top = tab.top;
    let mut fresh: Vec<&Message> = messages
        .iter()
        .filter(|message| {
            !message.local_only
                && message.body != MessageBody::Deleted
                && message.embeds.iter().any(|embed| is_tab_embed(embed.kind))
                && message
                    .seq
                    .is_some_and(|seq| top.is_none_or(|top| seq > top))
        })
        .collect();
    if !fresh.is_empty() {
        fresh.sort_by_key(|message| std::cmp::Reverse(message.seq));
        tab.top = tab.top.max(fresh[0].seq);
        let mut prepend = Vec::new();
        for message in fresh {
            let Some(seq) = message.seq else {
                continue;
            };
            for (position, embed) in message.embeds.iter().enumerate() {
                let position = position as u32;
                if is_tab_embed(embed.kind) && tab.seen.insert((seq, position)) {
                    prepend.push(EmbedHit {
                        seq,
                        position,
                        ts: message.ts,
                        sender: message.sender.clone(),
                        embed: embed.clone(),
                    });
                }
            }
        }
        if !prepend.is_empty() {
            tab.view.items.splice(0..0, prepend);
            changed = true;
        }
    }
    changed
}
