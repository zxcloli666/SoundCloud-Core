use std::collections::HashMap;

use sc_chat::{ChatResult, DEVICE_AGE_RULE_MS, Device, DeviceId, DeviceStatus, Millis};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::chat::Chat;
use crate::saved;

pub(crate) const QUIET_FILE: &str = "devices.json";

const REMIND_EVERY_MS: Millis = 24 * 3_600_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatAlertKind {
    Added,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatDeviceAlert {
    pub id: DeviceId,
    pub kind: ChatAlertKind,
    pub at: Millis,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatDevices {
    pub list: Vec<Device>,
    pub alerts: Vec<ChatDeviceAlert>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Quiet {
    pub(crate) quiet: HashMap<DeviceId, Millis>,
}

#[derive(Debug, Default)]
pub(crate) struct Alerts {
    shown: Vec<Device>,
    pub(crate) quiet: HashMap<DeviceId, Millis>,
    turn: u64,
    asked: u64,
    applied: u64,
}

impl Alerts {
    pub(crate) fn quiet_until(&self, id: DeviceId) -> Millis {
        self.quiet.get(&id).copied().unwrap_or(0)
    }
}

fn waiting(device: &Device, now: Millis) -> bool {
    device.status == DeviceStatus::Active
        && !device.history_unlocked
        && !device.current
        && now < device.created_at + DEVICE_AGE_RULE_MS
}

impl Chat {
    pub(crate) async fn load_devices(&self) -> ChatResult<()> {
        let ask = {
            let mut state = self.state();
            state.alerts.asked += 1;
            state.alerts.asked
        };
        let list = self.0.runtime.devices().await?;
        let now = self.0.clock.now_ms();
        let mut state = self.state();
        let alerts = &mut state.alerts;
        if ask <= alerts.applied {
            return Ok(());
        }
        alerts.applied = ask;
        alerts.shown = alerts
            .shown
            .iter()
            .filter_map(|shown| list.iter().find(|device| device.id == shown.id))
            .filter(|device| waiting(device, now))
            .cloned()
            .collect();
        self.publish_devices(alerts, list);
        Ok(())
    }

    pub(crate) fn device_added(&self, device: Device) {
        let alert = {
            let mut state = self.state();
            let alert = self.device_alert(&mut state, &device);
            let alerts = &mut state.alerts;
            alerts.asked += 1;
            alerts.applied = alerts.asked;
            self.note_alert(alerts, device);
            self.publish_alerts(alerts);
            alert
        };
        if let Some(alert) = alert {
            self.0.notifier.show(alert);
        }
    }

    fn remind(&self, id: DeviceId) {
        let mut state = self.state();
        let list = self.0.slices.devices.read(|devices| devices.list.clone());
        let Some(device) = list.iter().find(|device| device.id == id).cloned() else {
            return;
        };
        self.note_alert(&mut state.alerts, device);
        self.publish_devices(&state.alerts, list);
    }

    fn note_alert(&self, alerts: &mut Alerts, device: Device) {
        let now = self.0.clock.now_ms();
        alerts.shown.retain(|shown| shown.id != device.id);
        let quiet = alerts.quiet.get(&device.id).copied().unwrap_or(0);
        if !waiting(&device, now) {
            return;
        }
        if quiet <= now {
            alerts.shown.push(device);
        } else if quiet < device.created_at + DEVICE_AGE_RULE_MS {
            self.wake_alert(alerts, device.id, quiet);
        }
    }

    pub(crate) fn alert_seen(&self, id: DeviceId, later: bool) {
        let now = self.0.clock.now_ms();
        let mut state = self.state();
        let alerts = &mut state.alerts;
        let Some(at) = alerts.shown.iter().position(|device| device.id == id) else {
            return;
        };
        let device = alerts.shown.remove(at);
        let days = (now - device.created_at) / REMIND_EVERY_MS + 1;
        let next = device.created_at + days * REMIND_EVERY_MS;
        let end = device.created_at + DEVICE_AGE_RULE_MS;
        let until = if later && next < end { next } else { end };
        alerts.quiet.insert(id, until);
        self.save_quiet(alerts);
        if later && next < end {
            self.wake_alert(alerts, id, next);
        }
        self.publish_alerts(alerts);
    }

    fn wake_alert(&self, alerts: &mut Alerts, id: DeviceId, at: Millis) {
        alerts.turn += 1;
        let turn = alerts.turn;
        let weak = self.weak();
        let clock = self.0.clock.clone();
        self.0.handle.spawn(async move {
            clock
                .sleep(u64::try_from(at - clock.now_ms()).unwrap_or(0))
                .await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let chat = Chat(inner);
            if chat.state().alerts.turn == turn {
                chat.remind(id);
            }
        });
    }

    fn save_quiet(&self, alerts: &Alerts) {
        let now = self.0.clock.now_ms();
        let quiet = Quiet {
            quiet: alerts
                .quiet
                .iter()
                .filter(|(_, until)| **until > now)
                .map(|(id, until)| (*id, *until))
                .collect(),
        };
        saved::write(&self.0.dir.join(QUIET_FILE), &quiet);
    }

    fn publish_alerts(&self, alerts: &Alerts) {
        let list = self.0.slices.devices.read(|devices| devices.list.clone());
        self.publish_devices(alerts, list);
    }

    fn publish_devices(&self, alerts: &Alerts, list: Vec<Device>) {
        let alerts = alerts
            .shown
            .iter()
            .filter(|device| list.iter().any(|known| known.id == device.id))
            .map(|device| ChatDeviceAlert {
                id: device.id,
                kind: ChatAlertKind::Added,
                at: device.created_at,
            })
            .collect();
        let view = ChatDevices { list, alerts };
        let slice = &self.0.slices.devices;
        if slice.read(|current| *current != view) {
            slice.set(view);
        }
    }

    pub(crate) async fn device_action(&self, id: DeviceId, action: DeviceAction) -> ChatResult<()> {
        let runtime = &self.0.runtime;
        match action {
            DeviceAction::Confirm => runtime.confirm_device(id).await?,
            DeviceAction::NotMe => runtime.device_not_me(id).await?,
            DeviceAction::Remove => runtime.remove_device(id).await?,
        }
        {
            let mut state = self.state();
            state.alerts.shown.retain(|device| device.id != id);
            self.publish_alerts(&state.alerts);
        }
        if action != DeviceAction::Remove || self.0.runtime.core().is_some() {
            let _ = self.load_devices().await;
        }
        Ok(())
    }

    pub(crate) fn forget_devices(&self) {
        let mut state = self.state();
        let alerts = &mut state.alerts;
        alerts.shown.clear();
        alerts.quiet.clear();
        self.save_quiet(alerts);
        alerts.turn += 1;
        alerts.asked += 1;
        alerts.applied = alerts.asked;
        self.publish_devices(alerts, Vec::new());
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeviceAction {
    Confirm,
    NotMe,
    Remove,
}
