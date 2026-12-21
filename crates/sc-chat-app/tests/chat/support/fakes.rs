use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use sc_app::{FilePicker, OpenSpec, Picking, SaveSpec};
use sc_notify::{Alert, ClickHandler, Notifier, SoundKind};
use tokio::sync::watch;

#[derive(Default)]
pub struct Alerts {
    shown: watch::Sender<Vec<Alert>>,
    sounds: Mutex<Vec<SoundKind>>,
    click: Mutex<Option<ClickHandler>>,
}

impl Alerts {
    pub fn seen(&self) -> Vec<Alert> {
        self.shown.borrow().clone()
    }

    pub fn sounds(&self) -> Vec<SoundKind> {
        self.sounds.lock().unwrap().clone()
    }

    pub async fn until(&self, what: &str, count: usize) -> Vec<Alert> {
        let mut shown = self.shown.subscribe();
        tokio::time::timeout(
            Duration::from_secs(10),
            shown.wait_for(|s| s.len() >= count),
        )
        .await
        .unwrap_or_else(|_| panic!("{what}: alerts {:?}", self.seen()))
        .unwrap()
        .clone()
    }

    pub fn click(&self, id: &str) {
        let handler = self.click.lock().unwrap().clone();
        if let Some(handler) = handler {
            handler(id);
        }
    }
}

impl Notifier for Alerts {
    fn show(&self, alert: Alert) {
        self.shown.send_modify(|shown| shown.push(alert));
    }

    fn on_click(&self, handler: ClickHandler) {
        *self.click.lock().unwrap() = Some(handler);
    }

    fn clicked(&self, id: &str) {
        self.click(id);
    }

    fn play_sound(&self, sound: SoundKind) {
        self.sounds.lock().unwrap().push(sound);
    }
}

#[derive(Default)]
pub struct Picks {
    next: Mutex<VecDeque<Vec<PathBuf>>>,
    asked: Mutex<Vec<OpenSpec>>,
}

impl Picks {
    pub fn next(&self, paths: Vec<PathBuf>) {
        self.next.lock().unwrap().push_back(paths);
    }

    pub fn asked(&self) -> Vec<OpenSpec> {
        self.asked.lock().unwrap().clone()
    }
}

impl FilePicker for Picks {
    fn open(&self, spec: OpenSpec) -> Picking<Vec<PathBuf>> {
        self.asked.lock().unwrap().push(spec);
        let paths = self.next.lock().unwrap().pop_front().unwrap_or_default();
        Box::pin(async move { Ok(paths) })
    }

    fn save(&self, _spec: SaveSpec) -> Picking<Option<PathBuf>> {
        Box::pin(async { Ok(None) })
    }
}
