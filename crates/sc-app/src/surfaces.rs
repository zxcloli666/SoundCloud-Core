use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::watch;

#[derive(Default)]
struct Entry {
    native: Option<bool>,
    pages: HashMap<u64, bool>,
}

impl Entry {
    fn is_empty(&self) -> bool {
        self.native.is_none() && self.pages.is_empty()
    }

    fn visible(&self) -> bool {
        if self.native == Some(false) {
            return false;
        }
        if self.pages.is_empty() {
            return self.native == Some(true);
        }
        self.pages.values().any(|&shown| shown)
    }
}

#[derive(Default)]
struct State {
    touched: bool,
    entries: HashMap<String, Entry>,
}

impl State {
    fn drawing(&self) -> bool {
        if !self.touched {
            return true;
        }
        self.entries.values().any(Entry::visible)
    }
}

struct Inner {
    state: Mutex<State>,
    drawing: watch::Sender<bool>,
    rev: watch::Sender<u64>,
}

#[derive(Clone)]
pub(crate) struct Surfaces {
    inner: Arc<Inner>,
}

impl Surfaces {
    pub(crate) fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                state: Mutex::default(),
                drawing: watch::Sender::new(true),
                rev: watch::Sender::new(0),
            }),
        }
    }

    pub(crate) fn set_native(&self, id: &str, visible: bool) {
        self.mutate(|state| {
            state.entries.entry(id.to_owned()).or_default().native = Some(visible);
        });
    }

    pub(crate) fn drop_surface(&self, id: &str) {
        self.mutate(|state| {
            state.entries.remove(id);
        });
    }

    pub(crate) fn set_page(&self, id: &str, conn: u64, visible: bool) {
        self.mutate(|state| {
            state
                .entries
                .entry(id.to_owned())
                .or_default()
                .pages
                .insert(conn, visible);
        });
    }

    pub(crate) fn drop_page(&self, id: &str, conn: u64) {
        self.mutate(|state| {
            let empty = match state.entries.get_mut(id) {
                Some(entry) => {
                    entry.pages.remove(&conn);
                    entry.is_empty()
                }
                None => false,
            };
            if empty {
                state.entries.remove(id);
            }
        });
    }

    pub(crate) fn native(&self, id: &str) -> Option<bool> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entries
            .get(id)
            .and_then(|entry| entry.native)
    }

    pub(crate) fn drawing(&self) -> bool {
        *self.inner.drawing.borrow()
    }

    pub(crate) fn watch_drawing(&self) -> watch::Receiver<bool> {
        self.inner.drawing.subscribe()
    }

    pub(crate) fn watch_rev(&self) -> watch::Receiver<u64> {
        self.inner.rev.subscribe()
    }

    fn mutate(&self, edit: impl FnOnce(&mut State)) {
        let next = {
            let mut state = self
                .inner
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            state.touched = true;
            edit(&mut state);
            state.drawing()
        };
        self.inner.drawing.send_if_modified(|current| {
            if *current == next {
                return false;
            }
            *current = next;
            true
        });
        self.inner.rev.send_modify(|rev| *rev += 1);
    }
}
