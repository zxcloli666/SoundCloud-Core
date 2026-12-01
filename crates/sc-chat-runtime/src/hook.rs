use std::sync::{Arc, Mutex};

use sc_chat::async_trait;

#[async_trait]
pub trait BeforeWipe: Send + Sync {
    async fn before_wipe(&self);
}

#[derive(Default)]
pub(crate) struct Hooks(Mutex<Vec<Arc<dyn BeforeWipe>>>);

impl Hooks {
    pub(crate) fn add(&self, hook: Arc<dyn BeforeWipe>) {
        if let Ok(mut hooks) = self.0.lock() {
            hooks.push(hook);
        }
    }

    pub(crate) async fn run(&self) {
        let hooks = self.0.lock().map(|hooks| hooks.clone()).unwrap_or_default();
        for hook in hooks {
            hook.before_wipe().await;
        }
    }
}
