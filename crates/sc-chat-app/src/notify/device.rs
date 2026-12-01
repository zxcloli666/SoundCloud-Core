use sc_chat::{Device, DeviceStatus};
use sc_i18n::{text, text_with};
use sc_notify::{Alert, SoundKind, one_line};

use crate::chat::{Chat, State};

impl Chat {
    pub(crate) fn device_alert(&self, state: &mut State, device: &Device) -> Option<Alert> {
        let now = self.0.clock.now_ms();
        let window = self.0.window.get();
        let quiet = state.alerts.quiet_until(device.id) > now;
        let notes = &mut state.notes;
        let key = Self::device_alert_key(device.id);
        let wanted = !device.current
            && device.status == DeviceStatus::Active
            && notes.prefs.enabled
            && !window.focused
            && !quiet;
        if !wanted || !notes.history.first_alert(key.clone()) {
            return None;
        }
        notes.history.shown(key.clone());
        let name = one_line(&format!("{}, {}", device.name, device.platform));
        Some(Alert {
            id: key,
            title: Some(text(notes.lang, "chat.device_title")),
            body: text_with(notes.lang, "chat.device_body", &[("device", &name)]),
            sound: match notes.prefs.sound && !notes.streaming(window.fullscreen) {
                true => SoundKind::Default,
                false => SoundKind::Silent,
            },
            group: Some("devices".to_owned()),
        })
    }
}
