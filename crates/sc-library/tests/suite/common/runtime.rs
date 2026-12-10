use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use sc_app::{Opener, PortError, Window};
use sc_notify::{Alert, ClickHandler, Notifier};
use tokio::runtime::{Builder, EnterGuard, Handle, Runtime};
use tokio::sync::watch;

pub struct OwnedRuntime(Option<Runtime>);

impl OwnedRuntime {
    pub fn start() -> Self {
        let rt = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        Self(Some(rt))
    }

    pub fn handle(&self) -> Handle {
        self.0.as_ref().unwrap().handle().clone()
    }

    pub fn enter(&self) -> EnterGuard<'_> {
        self.0.as_ref().unwrap().enter()
    }
}

impl Drop for OwnedRuntime {
    fn drop(&mut self) {
        if let Some(rt) = self.0.take() {
            let _ = std::thread::spawn(move || drop(rt)).join();
        }
    }
}

#[derive(Default)]
pub struct TestNotifier {
    shown: watch::Sender<Vec<Alert>>,
    handlers: Mutex<Vec<ClickHandler>>,
}

impl TestNotifier {
    pub fn shown(&self) -> Vec<Alert> {
        self.shown.borrow().clone()
    }

    pub async fn wait(&self, what: &str, count: usize) -> Vec<Alert> {
        let mut rx = self.shown.subscribe();
        tokio::time::timeout(
            Duration::from_secs(30),
            rx.wait_for(|list| list.len() >= count),
        )
        .await
        .unwrap_or_else(|_| panic!("{what}: alerts {:?}", self.shown()))
        .unwrap()
        .clone()
    }
}

impl Notifier for TestNotifier {
    fn show(&self, alert: Alert) {
        self.shown.send_modify(|list| list.push(alert));
    }

    fn on_click(&self, handler: ClickHandler) {
        self.handlers.lock().unwrap().push(handler);
    }

    fn clicked(&self, id: &str) {
        let handlers = self.handlers.lock().unwrap().clone();
        for handler in handlers {
            handler(id);
        }
    }
}

#[derive(Default)]
pub struct TestOpener {
    revealed: Mutex<Vec<PathBuf>>,
}

impl TestOpener {
    pub fn revealed(&self) -> Vec<PathBuf> {
        self.revealed.lock().unwrap().clone()
    }
}

impl Opener for TestOpener {
    fn open_url(&self, _url: &str) -> Result<(), PortError> {
        Ok(())
    }

    fn reveal_path(&self, path: &Path) -> Result<(), PortError> {
        self.revealed.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
}

pub struct TestWindow;

impl Window for TestWindow {
    fn minimize(&self) -> Result<(), PortError> {
        Ok(())
    }

    fn toggle_maximize(&self) -> Result<(), PortError> {
        Ok(())
    }

    fn close(&self) -> Result<(), PortError> {
        Ok(())
    }

    fn start_drag(&self) -> Result<(), PortError> {
        Ok(())
    }

    fn set_fullscreen(&self, _fullscreen: bool) -> Result<(), PortError> {
        Ok(())
    }

    fn is_fullscreen(&self) -> Result<bool, PortError> {
        Ok(false)
    }
}
