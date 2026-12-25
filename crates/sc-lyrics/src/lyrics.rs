use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use sc_api::Api;
use sc_app::{Event, Family, Slice, Store as AppStore};
use sc_auth::Auth;
use sc_library::Library;
use sc_player::Player;
use sc_settings::SettingsHandle;
use sc_store::Doc;
use tokio::runtime::Handle;
use tokio::sync::{Notify, watch};
use tokio::task::AbortHandle;
use tokio::time::Instant;

use crate::comments::Comments;
use crate::content::Content;
use crate::display::{self, Display};
use crate::find::Find;
use crate::offsets::Offsets;
use crate::own::OwnDoc;
use crate::timing::Timing;
use crate::view::{
    CommentsTimeline, EditTab, FindView, LyricsActive, LyricsEntry, LyricsNotice, LyricsStatus,
};

pub(crate) const LOCAL_PREFIX: &str = "local:tracks:";
const CACHE_CAP: usize = 24;

#[derive(Default)]
pub(crate) struct Slot {
    pub content: Option<Content>,
    pub display: Option<Display>,
    pub built: f64,
    pub rev: u32,
    pub fetching: bool,
    pub failed: bool,
    pub polling: bool,
    pub started: Option<Instant>,
    pub task: Option<AbortHandle>,
    pub align_requesting: bool,
    pub align_task: Option<AbortHandle>,
    pub round: u64,
    pub used: u64,
}

#[derive(Default)]
pub(crate) struct State {
    pub slots: HashMap<String, Slot>,
    pub used: u64,
    pub rev: u32,
    pub watch: HashMap<String, u32>,
    pub follow: bool,
    pub discord: bool,
    pub comments: Comments,
    pub find: Find,
    pub playing: Option<String>,
    pub flushing: bool,
    pub retrying: bool,
    pub last_at: u64,
    pub turns: HashMap<String, Turn>,
}

#[derive(Default)]
pub(crate) struct Turn {
    pub lock: std::sync::Arc<tokio::sync::Mutex<()>>,
    pub round: u64,
}

pub(crate) struct Inner {
    pub state: Mutex<State>,
    pub api: Api,
    pub auth: Auth,
    pub player: Player,
    pub settings: SettingsHandle,
    pub library: Library,
    pub store: AppStore,
    pub runtime: Handle,
    pub timing: Timing,
    pub offsets: Doc<Offsets>,
    pub own: Doc<OwnDoc>,
    pub entries: Family<LyricsEntry>,
    pub active: Slice<LyricsActive>,
    pub comments: Slice<CommentsTimeline>,
    pub find: Slice<FindView>,
    pub notice: Event<LyricsNotice>,
    pub discord: watch::Sender<Option<String>>,
    pub drawing: watch::Receiver<bool>,
    pub wake: Arc<Notify>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        for slot in state.slots.values_mut() {
            if let Some(task) = slot.task.take() {
                task.abort();
            }
            if let Some(task) = slot.align_task.take() {
                task.abort();
            }
        }
        state.find.stop();
    }
}

#[derive(Clone)]
pub struct Lyrics(pub(crate) Arc<Inner>);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Demand {
    No,
    Quiet,
    Full,
}

impl Lyrics {
    pub(crate) fn weak(&self) -> Weak<Inner> {
        Arc::downgrade(&self.0)
    }

    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn wake(&self) {
        self.0.wake.notify_one();
    }

    pub fn offset(&self, urn: &str) -> f64 {
        self.0.offsets.read(|offsets| offsets.get(urn))
    }

    pub(crate) fn user(&self) -> Option<String> {
        self.0.auth.session().user.map(|user| user.user.urn)
    }

    pub(crate) fn publish(&self, state: &mut State, urn: &str) {
        let offset = self.offset(urn);
        let State { slots, rev, .. } = state;
        let Some(slot) = slots.get_mut(urn) else {
            return;
        };
        slot.refresh(offset, rev);
        if !*self.0.drawing.borrow() {
            return;
        }
        let entry = slot.entry(offset);
        if self.0.entries.read(urn, |known| *known == entry) != Some(true) {
            self.0.entries.set(urn, entry);
        }
        self.publish_find(state);
    }

    pub(crate) fn demand(&self, state: &State, urn: &str, playing: Option<&str>) -> Demand {
        let drawing = *self.0.drawing.borrow();
        let current = playing == Some(urn);
        if drawing && (state.watch.contains_key(urn) || (state.follow && current)) {
            Demand::Full
        } else if state.discord && current {
            Demand::Quiet
        } else {
            Demand::No
        }
    }

    pub(crate) fn trim(&self, state: &mut State, playing: Option<&str>) {
        while state.slots.len() > CACHE_CAP {
            let pinned: HashSet<&str> = state
                .watch
                .keys()
                .map(String::as_str)
                .chain(playing)
                .chain(state.find.urn.as_deref())
                .collect();
            let oldest = state
                .slots
                .iter()
                .filter(|(urn, slot)| {
                    !pinned.contains(urn.as_str())
                        && slot.task.is_none()
                        && !slot.align_requesting
                        && slot.align_task.is_none()
                })
                .min_by_key(|(_, slot)| slot.used)
                .map(|(urn, _)| urn.clone());
            let Some(urn) = oldest else {
                return;
            };
            state.slots.remove(&urn);
            self.0.entries.remove(&urn);
        }
    }
}

impl Slot {
    pub(crate) fn refresh(&mut self, offset: f64, rev: &mut u32) {
        let Some(content) = &self.content else {
            self.display = None;
            return;
        };
        if self.display.is_some() && self.built == offset {
            return;
        }
        self.display = Some(display::build(&display::shift(&content.lines, offset)));
        self.built = offset;
        *rev = rev.wrapping_add(1);
        self.rev = *rev;
    }

    pub(crate) fn drop_display(&mut self) {
        self.display = None;
    }

    fn entry(&self, offset: f64) -> LyricsEntry {
        let content = self.content.as_ref();
        let lines = self
            .display
            .as_ref()
            .map(|display| display.lines.clone())
            .unwrap_or_default();
        let status = if !lines.is_empty() {
            LyricsStatus::Synced
        } else if content.is_some_and(Content::has_plain) {
            LyricsStatus::Plain
        } else if self.fetching || self.polling {
            LyricsStatus::Loading
        } else if self.failed {
            LyricsStatus::Error
        } else if content.is_some_and(|content| content.pending) {
            LyricsStatus::Pending
        } else {
            LyricsStatus::None
        };
        let own = content.is_some_and(|content| content.own);
        let lrclib_id = content.and_then(|content| content.lrclib_id);
        let has_words = lines.iter().any(|line| line.words);
        LyricsEntry {
            status,
            rev: self.rev,
            polling: self.polling,
            source: content.map(|content| content.source).unwrap_or_default(),
            language: content.and_then(|content| content.language.clone()),
            own,
            lrclib_id,
            unsynced: content.is_some_and(|content| content.unsynced),
            plain: content
                .filter(|content| content.has_plain())
                .and_then(|content| content.plain.clone()),
            lines,
            has_words,
            offset,
            edit: if own && lrclib_id.is_none() {
                EditTab::Paste
            } else {
                EditTab::Find
            },
            align_status: content.and_then(|content| content.align_status),
            align_requesting: self.align_requesting,
        }
    }
}

pub(crate) fn is_local(urn: &str) -> bool {
    urn.starts_with(LOCAL_PREFIX)
}
