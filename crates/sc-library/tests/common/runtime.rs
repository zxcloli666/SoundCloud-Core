use std::sync::Mutex;
use std::time::Duration;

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
