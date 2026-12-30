mod engine;
mod keep;
mod land;
mod probe;
mod publish;
mod pull;
mod resort;
mod sweep;

use std::collections::HashMap;

use tokio::task::AbortHandle;
use tokio::time::Instant;

use crate::collection::CollectionSync;
use crate::fetch::Next;
use crate::keys::{ItemKind, ListKey};
use crate::pages::PageData;
use crate::plans::{Paging, Plan};
use crate::view::ListError;

#[derive(Default)]
pub(crate) struct Queries {
    pub map: HashMap<ListKey, Query>,
    pub anchors: HashMap<String, u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Load {
    First,
    More,
    Refresh,
    RefreshWave,
    RefreshStation(crate::pages::ClusterId),
}

pub(crate) struct Run {
    pub load: Load,
    pub task: AbortHandle,
}

pub(crate) struct Query {
    pub key: ListKey,
    pub plan: Plan,
    pub kind: ItemKind,
    pub watchers: u32,
    pub idle_since: Option<Instant>,
    pub items: Vec<String>,
    pub page: Option<PageData>,
    pub syncs: Vec<Option<CollectionSync>>,
    pub next: Option<Next>,
    pub loaded_at: Option<Instant>,
    pub updated_at: u64,
    pub total: Option<u64>,
    pub invalid: bool,
    pub run: Option<Run>,
    pub seq: u64,
    pub error: Option<ListError>,
    pub stalled: bool,
    pub loads: u32,
    pub partial: bool,
    pub capped: bool,
    pub polls: u32,
    pub probe: Option<AbortHandle>,
    pub timer: Option<AbortHandle>,
}

impl Query {
    pub fn new(key: ListKey) -> Self {
        let plan = key.plan();
        Self {
            kind: plan.kind,
            plan,
            key,
            watchers: 0,
            idle_since: Some(Instant::now()),
            items: Vec::new(),
            page: None,
            syncs: Vec::new(),
            next: None,
            loaded_at: None,
            updated_at: 0,
            total: None,
            invalid: false,
            run: None,
            seq: 0,
            error: None,
            stalled: false,
            loads: 0,
            partial: false,
            capped: false,
            polls: 0,
            probe: None,
            timer: None,
        }
    }

    pub fn head(&self) -> Option<&CollectionSync> {
        self.syncs.first().and_then(Option::as_ref)
    }

    pub fn stuck(&self) -> bool {
        let head = self.head();
        let refused = head.is_some_and(|sync| sync.error_code.is_some());
        match self.plan.paging {
            Paging::Pages(_) if self.plan.popular => refused || self.partial,
            Paging::Pages(_) => refused || head.is_some_and(CollectionSync::waiting),
            _ => false,
        }
    }

    pub fn wants(&self) -> Option<Load> {
        let Some(loaded_at) = self.loaded_at else {
            return Some(Load::First);
        };
        let stale = self
            .plan
            .stale
            .is_some_and(|stale| loaded_at.elapsed() >= stale);
        (self.invalid || stale).then_some(Load::Refresh)
    }

    pub fn stop_timers(&mut self) {
        if let Some(probe) = self.probe.take() {
            probe.abort();
        }
        if let Some(timer) = self.timer.take() {
            timer.abort();
        }
    }

    pub fn stop(&mut self) {
        self.stop_timers();
        if let Some(run) = self.run.take() {
            run.task.abort();
        }
    }

    pub fn forget(&mut self) {
        self.stop();
        self.items.clear();
        self.page = None;
        self.syncs.clear();
        self.next = None;
        self.loaded_at = None;
        self.updated_at = 0;
        self.total = None;
        self.error = None;
        self.stalled = false;
        self.loads = 0;
        self.partial = false;
        self.capped = false;
        self.polls = 0;
        self.kind = self.plan.kind;
        self.seq += 1;
    }
}
