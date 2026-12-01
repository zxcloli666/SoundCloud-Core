#![allow(dead_code)]

use std::path::Path;
use std::sync::{Arc, Mutex};

use sc_app::{App, Builder, Config, NoPicker, Opener, PortError, Ports, Window};
use tokio::runtime::Handle;

#[derive(Default)]
pub struct Calls {
    pub log: Mutex<Vec<String>>,
}

impl Calls {
    fn push(&self, call: impl Into<String>) {
        self.log.lock().unwrap().push(call.into());
    }

    pub fn taken(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }
}

struct FakeWindow(Arc<Calls>);

impl Window for FakeWindow {
    fn minimize(&self) -> Result<(), PortError> {
        self.0.push("minimize");
        Ok(())
    }

    fn toggle_maximize(&self) -> Result<(), PortError> {
        self.0.push("toggle_maximize");
        Ok(())
    }

    fn close(&self) -> Result<(), PortError> {
        Err(PortError::new("window is gone"))
    }

    fn start_drag(&self) -> Result<(), PortError> {
        self.0.push("start_drag");
        Ok(())
    }

    fn set_fullscreen(&self, fullscreen: bool) -> Result<(), PortError> {
        self.0.push(format!("set_fullscreen {fullscreen}"));
        Ok(())
    }

    fn is_fullscreen(&self) -> Result<bool, PortError> {
        Ok(true)
    }
}

struct FakeOpener(Arc<Calls>);

impl Opener for FakeOpener {
    fn open_url(&self, url: &str) -> Result<(), PortError> {
        self.0.push(format!("open_url {url}"));
        Ok(())
    }

    fn reveal_path(&self, path: &Path) -> Result<(), PortError> {
        self.0.push(format!("reveal_path {}", path.display()));
        Ok(())
    }
}

pub fn builder(calls: &Arc<Calls>) -> Builder {
    let config = Config {
        version: "1.2.3".into(),
        data_dir: "data".into(),
        cache_dir: "cache".into(),
    };
    let ports = Ports {
        window: Arc::new(FakeWindow(calls.clone())),
        opener: Arc::new(FakeOpener(calls.clone())),
        picker: Arc::new(NoPicker),
    };
    App::builder(config, Handle::current(), ports)
}
