use std::path::{Path, PathBuf};

use sc_app::WindowState;
use sc_chat::NotifyPrefs;
use sc_i18n::Lang;

use crate::chat::Chat;
use crate::saved;

const FILE: &str = "notify.json";

pub(crate) fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

pub(crate) fn read(dir: &Path) -> NotifyPrefs {
    saved::read(&path(dir)).unwrap_or_default()
}

impl Chat {
    pub(crate) fn put_notify(&self, prefs: NotifyPrefs) {
        let mut state = self.state();
        if state.notes.prefs == prefs {
            return;
        }
        saved::write(&path(&self.0.dir), &prefs);
        state.notes.prefs = prefs;
        self.0.slices.notify.set(prefs);
    }

    pub fn set_streaming(&self, on: bool) {
        self.state().notes.obs = on;
    }

    pub(crate) fn language_changed(&self, code: &str) {
        self.state().notes.lang = Lang::parse(code);
    }

    pub(crate) fn window_moved(&self, window: &WindowState) {
        let open = {
            let mut state = self.state();
            let notes = &mut state.notes;
            let came = window.focused && !notes.focused;
            notes.focused = window.focused;
            match came {
                true => notes.history.take_open(),
                false => None,
            }
        };
        if let Some(key) = open {
            self.alert_clicked(&key);
        }
    }
}
