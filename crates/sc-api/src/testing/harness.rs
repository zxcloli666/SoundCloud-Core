use std::path::Path;
use std::sync::Arc;

use sc_app::{App, Builder, Config, FilePicker, NoPicker, Opener, PortError, Ports, Window};
use sc_net::wreq::{Proxy, Uri};
use sc_net::{Net, NetConfig, SystemProxy};

use crate::api::{Beacon, Endpoints};

struct DirectOnly;

impl SystemProxy for DirectOnly {
    fn proxy_for(&self, _uri: &Uri) -> Option<Proxy> {
        None
    }
}

pub fn net(root: &Path) -> Net {
    let mut config = NetConfig::new(root.join("data"), root.join("cache"));
    config.system_proxy = Some(Arc::new(DirectOnly));
    Net::new(config).unwrap()
}

pub fn endpoints(main: &str, star: &str, status: &str) -> Endpoints {
    Endpoints {
        main: main.to_string(),
        star: star.to_string(),
        status: format!("{status}/verdict"),
        beacons: vec![Beacon {
            url: format!("{status}/beacon"),
            status: 204,
            body_starts: String::new(),
        }],
    }
}

pub fn app_builder(root: &Path) -> Builder {
    app_builder_with(root, Arc::new(NoPicker))
}

pub fn app_builder_with(root: &Path, picker: Arc<dyn FilePicker>) -> Builder {
    let config = Config {
        version: "0.1.0".into(),
        data_dir: root.join("data"),
        cache_dir: root.join("cache"),
    };
    let ports = Ports {
        window: Arc::new(NoWindow),
        opener: Arc::new(NoOpener),
        picker,
    };
    App::builder(config, tokio::runtime::Handle::current(), ports)
}

struct NoWindow;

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

struct NoOpener;

impl Opener for NoOpener {
    fn open_url(&self, _url: &str) -> Result<(), PortError> {
        Ok(())
    }

    fn reveal_path(&self, _path: &Path) -> Result<(), PortError> {
        Ok(())
    }
}
