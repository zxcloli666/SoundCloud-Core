use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use sc_app::{Opener, PortError, Window};
use sc_notify::{Badge, BadgeState};
use tokio::sync::watch;

#[derive(Default)]
pub struct Opened(Mutex<Vec<String>>);

impl Opened {
    pub fn urls(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

impl Opener for Opened {
    fn open_url(&self, url: &str) -> Result<(), PortError> {
        self.0.lock().unwrap().push(url.to_owned());
        Ok(())
    }

    fn reveal_path(&self, _path: &Path) -> Result<(), PortError> {
        Ok(())
    }
}

pub struct NoWindow;

impl Window for NoWindow {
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

pub struct Badges(watch::Sender<Vec<BadgeState>>);

impl Default for Badges {
    fn default() -> Self {
        Self(watch::Sender::new(Vec::new()))
    }
}

impl Badges {
    pub fn seen(&self) -> Vec<BadgeState> {
        self.0.borrow().clone()
    }

    pub async fn until(&self, what: &str, wanted: BadgeState) {
        let mut seen = self.0.subscribe();
        tokio::time::timeout(
            Duration::from_secs(10),
            seen.wait_for(|all| all.last() == Some(&wanted)),
        )
        .await
        .unwrap_or_else(|_| panic!("{what}: badge {:?}", self.seen()))
        .unwrap();
    }
}

impl Badge for Badges {
    fn set(&self, state: BadgeState) {
        self.0.send_modify(|seen| seen.push(state));
    }
}
