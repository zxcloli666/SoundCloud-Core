use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sc_chat::{ChatConfig, ChatSettings, ChatStatus, ConvId, UserId};
use tokio::sync::watch;

use crate::{DeviceLimit, ResetPlan};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub chat: ChatStatus,
    pub config: Option<ChatConfig>,
    pub device_limit: Option<DeviceLimit>,
    pub reset_plan: ResetPlan,
    pub settings: Option<ChatSettings>,
    pub blocked: BTreeSet<UserId>,
    pub typing: BTreeMap<ConvId, Vec<UserId>>,
    pub checking: bool,
}

type Observer = Arc<dyn Fn(&Status) + Send + Sync>;

pub(crate) struct StatusCell {
    status: watch::Sender<Status>,
    observer: Mutex<Option<Observer>>,
}

impl StatusCell {
    pub(crate) fn new(reset_plan: ResetPlan) -> Self {
        Self {
            status: watch::Sender::new(Status {
                chat: ChatStatus::off(),
                config: None,
                device_limit: None,
                reset_plan,
                settings: None,
                blocked: BTreeSet::new(),
                typing: BTreeMap::new(),
                checking: false,
            }),
            observer: Mutex::new(None),
        }
    }

    pub(crate) fn subscribe(&self) -> watch::Receiver<Status> {
        self.status.subscribe()
    }

    pub(crate) fn read<T>(&self, pick: impl FnOnce(&Status) -> T) -> T {
        pick(&self.status.borrow())
    }

    pub(crate) fn update(&self, change: impl FnOnce(&mut Status)) {
        let observer = self.locked();
        let modified = self.status.send_if_modified(|status| {
            let before = status.clone();
            change(status);
            *status != before
        });
        if modified && let Some(observe) = observer.as_ref() {
            let now = self.status.borrow().clone();
            observe(&now);
        }
    }

    pub(crate) fn observe(&self, observe: Observer) {
        let mut observer = self.locked();
        let now = self.status.borrow().clone();
        observe(&now);
        *observer = Some(observe);
    }

    fn locked(&self) -> MutexGuard<'_, Option<Observer>> {
        self.observer.lock().unwrap_or_else(PoisonError::into_inner)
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
