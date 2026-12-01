use std::collections::{BTreeMap, BTreeSet};

use sc_chat::{ChatConfig, ChatStatus, ConvId, UserId};
use tokio::sync::watch;

use crate::{DeviceLimit, ResetPlan};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub chat: ChatStatus,
    pub config: Option<ChatConfig>,
    pub device_limit: Option<DeviceLimit>,
    pub reset_plan: ResetPlan,
    pub blocked: BTreeSet<UserId>,
    pub typing: BTreeMap<ConvId, Vec<UserId>>,
    pub checking: bool,
}

pub(crate) struct StatusCell(watch::Sender<Status>);

impl StatusCell {
    pub(crate) fn new(reset_plan: ResetPlan) -> Self {
        Self(watch::Sender::new(Status {
            chat: ChatStatus::off(),
            config: None,
            device_limit: None,
            reset_plan,
            blocked: BTreeSet::new(),
            typing: BTreeMap::new(),
            checking: false,
        }))
    }

    pub(crate) fn subscribe(&self) -> watch::Receiver<Status> {
        self.0.subscribe()
    }

    pub(crate) fn read<T>(&self, pick: impl FnOnce(&Status) -> T) -> T {
        pick(&self.0.borrow())
    }

    pub(crate) fn update(&self, change: impl FnOnce(&mut Status)) {
        self.0.send_if_modified(|status| {
            let before = status.clone();
            change(status);
            *status != before
        });
    }
}

pub(crate) fn take_engine_part(status: &mut ChatStatus, engine: &ChatStatus) {
    status.online = engine.online;
    status.tier = engine.tier;
    status.history = engine.history.clone();
    status.unread = engine.unread;
    status.mentions = engine.mentions;
    status.requests = engine.requests;
}

#[cfg(test)]
#[path = "status_tests.rs"]
mod tests;
