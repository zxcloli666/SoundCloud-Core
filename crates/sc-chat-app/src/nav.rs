use sc_chat::ConvId;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::chat::Chat;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatView {
    #[default]
    Hidden,
    List,
    Thread,
    Settings,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatNav {
    pub dock: bool,
    pub view: ChatView,
    pub conv: Option<ConvId>,
}

impl Chat {
    pub(crate) fn show(&self, nav: ChatNav) {
        let changed = {
            let mut state = self.state();
            let changed = state.nav != nav;
            state.nav = nav;
            changed
        };
        if changed {
            self.republish();
            self.clear_stale_drop();
        }
        self.refocus();
    }

    pub(crate) fn window_changed(&self, foreground: bool) {
        self.0.foreground.send_if_modified(|current| {
            let changed = *current != foreground;
            *current = foreground;
            changed
        });
        self.refocus();
    }

    pub(crate) fn refocus(&self) {
        let mut state = self.state();
        let foreground = *self.0.foreground.borrow();
        let focus = match state.nav.view {
            ChatView::Thread if foreground => state.nav.conv,
            _ => None,
        };
        if state.focus == focus {
            return;
        }
        state.focus = focus;
        if let Some(conv) = focus {
            self.toast_seen(&mut state, conv);
        }
        self.0.runtime.set_focus(focus);
    }
}
