use sc_chat::{ConvId, MessagesEvent, MessagesOrigin, PreviewMode};
use sc_notify::{Alert, SoundKind};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::alert::said;
use super::toasts::Toast;
use super::{allowed, pick};
use crate::chat::Chat;
use crate::nav::{ChatNav, ChatView};

const CHAT: &str = "chat:";
const DEVICE: &str = "device:";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatOpened {
    pub conv: Option<ConvId>,
}

impl Chat {
    pub(crate) async fn notify_messages(&self, event: &MessagesEvent) {
        if event.origin != MessagesOrigin::Sync || event.messages.is_empty() {
            return;
        }
        let conv = event.conversation_id;
        let (me, blocked) = {
            let status = self.0.status.borrow();
            (status.chat.user_id.clone(), status.blocked.clone())
        };
        let Some(me) = me else {
            return;
        };
        let senders: Vec<_> = event.messages.iter().map(|m| m.sender.clone()).collect();
        let found = self
            .0
            .runtime
            .blocking(move |core| Ok((core.store.conversation(conv)?, core.store.users(&senders)?)))
            .await;
        let Ok((Some(summary), users)) = found else {
            return;
        };
        let now = self.0.clock.now_ms();
        let window = self.0.window.get();
        let mut guard = self.state();
        let state = &mut *guard;
        let notes = &mut state.notes;
        let seen = notes.seen.get(&conv).copied().unwrap_or(0);
        let floor = seen.max(summary.last_read_seq);
        let top = event.messages.iter().filter_map(|m| m.seq).max();
        notes.seen.insert(conv, top.unwrap_or(0).max(seen));
        let Some((message, reason)) = pick(&event.messages, &me, &blocked, notes.since, floor, now)
        else {
            return;
        };
        if !notes.prefs.enabled || !allowed(reason, &summary, now) {
            return;
        }
        let streaming = notes.streaming(window.fullscreen);
        let mode = match notes.prefs.preview {
            PreviewMode::Full if streaming => PreviewMode::NameOnly,
            mode => mode,
        };
        let said = said(message, reason, &summary, &users, mode, notes.lang);
        if window.focused {
            if state.focus == Some(conv) {
                return;
            }
            let play = notes.prefs.sound && notes.prefs.in_app_sound && !streaming;
            let toast = Toast {
                conv,
                title: said.title,
                body: said.parts,
                at: message.ts,
                mention: reason != super::Reason::Post,
            };
            self.push_toast(state, toast);
            drop(guard);
            if play {
                self.0.notifier.play_sound(SoundKind::Message);
            }
            return;
        }
        let key = format!("{CHAT}{conv}");
        if !reason.personal() && notes.history.is_throttled(&key) {
            return;
        }
        notes.history.shown(key.clone());
        let alert = Alert {
            id: key,
            title: said.title,
            body: said.line,
            sound: match notes.prefs.sound && !streaming {
                true => SoundKind::Message,
                false => SoundKind::Silent,
            },
            group: Some(conv.to_string()),
        };
        drop(guard);
        self.0.notifier.show(alert);
    }

    pub(crate) fn alert_clicked(&self, id: &str) {
        let conv = id
            .strip_prefix(CHAT)
            .and_then(|raw| raw.parse::<ConvId>().ok());
        let device = id.starts_with(DEVICE);
        if conv.is_none() && !device {
            return;
        }
        let dock = {
            let mut state = self.state();
            state.notes.history.opened(id);
            state.nav.dock
        };
        self.0.slices.opened.emit(&ChatOpened { conv });
        let view = match conv {
            Some(_) => ChatView::Thread,
            None => ChatView::Settings,
        };
        self.show(ChatNav { dock, view, conv });
    }

    pub(crate) fn device_alert_key(id: impl std::fmt::Display) -> String {
        format!("{DEVICE}{id}")
    }
}
