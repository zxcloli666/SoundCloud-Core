use std::collections::{HashMap, HashSet};

use sc_chat::{ConvId, Millis};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::chat::{Chat, State};
use crate::segments::ChatSegment;

pub(crate) const TOASTS_MAX: usize = 3;
pub(crate) const TOAST_MS: u64 = 6_500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatToast {
    pub id: u64,
    pub conv: ConvId,
    pub title: Option<String>,
    pub body: Vec<ChatSegment>,
    pub at: Millis,
    pub count: u32,
    pub mention: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Toasts {
    shown: Vec<ChatToast>,
    stamps: HashMap<ConvId, u64>,
    held: HashSet<ConvId>,
    next: u64,
}

impl Toasts {
    fn stamp(&mut self, conv: ConvId) -> u64 {
        self.next += 1;
        self.stamps.insert(conv, self.next);
        self.next
    }

    fn drop_conv(&mut self, conv: ConvId) -> bool {
        self.stamps.remove(&conv);
        self.held.remove(&conv);
        let before = self.shown.len();
        self.shown.retain(|toast| toast.conv != conv);
        before != self.shown.len()
    }
}

pub(crate) struct Toast {
    pub(crate) conv: ConvId,
    pub(crate) title: Option<String>,
    pub(crate) body: Vec<ChatSegment>,
    pub(crate) at: Millis,
    pub(crate) mention: bool,
}

impl Chat {
    pub(crate) fn push_toast(&self, state: &mut State, toast: Toast) {
        let toasts = &mut state.notes.toasts;
        let count = match toasts
            .shown
            .iter()
            .position(|shown| shown.conv == toast.conv)
        {
            Some(at) => toasts.shown.remove(at).count + 1,
            None => 1,
        };
        toasts.next += 1;
        let id = toasts.next;
        toasts.shown.insert(
            0,
            ChatToast {
                id,
                conv: toast.conv,
                title: toast.title,
                body: toast.body,
                at: toast.at,
                count,
                mention: toast.mention,
            },
        );
        for gone in toasts.shown.split_off(TOASTS_MAX.min(toasts.shown.len())) {
            toasts.stamps.remove(&gone.conv);
            toasts.held.remove(&gone.conv);
        }
        if !toasts.held.contains(&toast.conv) {
            let stamp = toasts.stamp(toast.conv);
            self.expire_later(toast.conv, stamp);
        }
        self.publish_toasts(state);
    }

    pub(crate) fn hold_toast(&self, conv: ConvId, held: bool) {
        let mut state = self.state();
        let toasts = &mut state.notes.toasts;
        if !toasts.shown.iter().any(|toast| toast.conv == conv) {
            return;
        }
        if held {
            toasts.held.insert(conv);
            toasts.stamps.remove(&conv);
        } else if toasts.held.remove(&conv) {
            let stamp = toasts.stamp(conv);
            self.expire_later(conv, stamp);
        }
    }

    pub(crate) fn dismiss_toast(&self, conv: ConvId) {
        let mut state = self.state();
        if state.notes.toasts.drop_conv(conv) {
            self.publish_toasts(&state);
        }
    }

    pub(crate) fn toast_seen(&self, state: &mut State, conv: ConvId) {
        if state.notes.toasts.drop_conv(conv) {
            self.publish_toasts(state);
        }
    }

    pub(crate) fn forget_toasts(&self, state: &mut State) {
        state.notes.toasts = Toasts::default();
        self.publish_toasts(state);
    }

    fn expire_later(&self, conv: ConvId, stamp: u64) {
        let weak = self.weak();
        let clock = self.0.clock.clone();
        self.0.handle.spawn(async move {
            clock.sleep(TOAST_MS).await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let chat = Chat(inner);
            let mut state = chat.state();
            if state.notes.toasts.stamps.get(&conv) == Some(&stamp) {
                state.notes.toasts.drop_conv(conv);
                chat.publish_toasts(&state);
            }
        });
    }

    fn publish_toasts(&self, state: &State) {
        let view = &state.notes.toasts.shown;
        let slice = &self.0.slices.toasts;
        if slice.read(|current| current != view) {
            slice.set(view.clone());
        }
    }
}
