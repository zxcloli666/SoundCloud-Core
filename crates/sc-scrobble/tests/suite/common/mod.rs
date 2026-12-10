#![allow(dead_code, unused_imports)]

mod server;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_app::{App, Config, NoPicker, Opener, PortError, Ports, Window};
use sc_net::{Net, NetConfig};
use sc_scrobble::{Endpoints, LastfmKeys, ScrobbleConfig, Scrobbler, Timing};
use sc_store::Store;
use tokio::runtime::Handle;

pub use server::{Seen, Server};

#[derive(Default)]
pub struct Opened {
    pub urls: Mutex<Vec<String>>,
    pub fail: Mutex<bool>,
}

struct StubWindow;

impl Window for StubWindow {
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

struct StubOpener(Arc<Opened>);

impl Opener for StubOpener {
    fn open_url(&self, url: &str) -> Result<(), PortError> {
        if *self.0.fail.lock().unwrap() {
            return Err(PortError::new("no browser"));
        }
        self.0.urls.lock().unwrap().push(url.to_owned());
        Ok(())
    }

    fn reveal_path(&self, _path: &Path) -> Result<(), PortError> {
        Ok(())
    }
}

pub struct Rig {
    pub app: App,
    pub scrobbler: Scrobbler,
    pub opened: Arc<Opened>,
    pub dir: PathBuf,
    _temp: Option<tempfile::TempDir>,
}

pub fn config(lastfm: &Server, listenbrainz: &Server) -> ScrobbleConfig {
    ScrobbleConfig {
        lastfm: Some(LastfmKeys {
            key: "key".into(),
            secret: "secret".into(),
        }),
        endpoints: Endpoints {
            lastfm_api: format!("{}/2.0/", lastfm.base),
            lastfm_auth_page: format!("{}/auth/", lastfm.base),
            listenbrainz_api: format!("{}/1", listenbrainz.base),
            listenbrainz_site: format!("{}/user", listenbrainz.base),
        },
        timing: Timing {
            first_flush: Duration::from_secs(3600),
            flush_every: Duration::from_secs(3600),
            auth_poll: Duration::from_millis(20),
            auth_timeout: Duration::from_secs(30),
        },
    }
}

pub fn rig(config: ScrobbleConfig) -> Rig {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().to_path_buf();
    let mut rig = rig_in(&dir, config, |_| {});
    rig._temp = Some(temp);
    rig
}

pub fn rig_in(dir: &Path, config: ScrobbleConfig, extra: impl FnOnce(&mut sc_app::Builder)) -> Rig {
    let net = Net::new(NetConfig::new(dir.join("net"), dir.join("cache"))).unwrap();
    let opened = Arc::new(Opened::default());
    let ports = Ports {
        window: Arc::new(StubWindow),
        opener: Arc::new(StubOpener(opened.clone())),
        picker: Arc::new(NoPicker),
    };
    let app_config = Config {
        version: "9.2.0".into(),
        data_dir: dir.to_path_buf(),
        cache_dir: dir.join("cache"),
    };
    let store = Store::new(dir, Handle::current()).with_throttle(Duration::from_millis(10));
    let mut builder = App::builder(app_config, Handle::current(), ports);
    extra(&mut builder);
    let scrobbler = sc_scrobble::register(&mut builder, net, &store, config).unwrap();
    Rig {
        app: builder.build(),
        scrobbler,
        opened,
        dir: dir.to_path_buf(),
        _temp: None,
    }
}

pub async fn until(what: &str, mut ready: impl FnMut() -> bool) {
    for _ in 0..300 {
        if ready() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for {what}");
}
