#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use image::{Rgba, RgbaImage};
use sc_app::testing::ScriptedPicker;
use sc_app::{App, Body, Change, Config, Opener, PortError, Ports, Request, Response, Window};
use sc_app_icon::{AppIcon, AppIconDriver, Deps, Icon};
use sc_rpc::RpcError;
use sc_settings::SettingsHandle;
use sc_store::Store;
use serde_json::{Value, json};
use tokio::sync::watch;

const LIMIT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    pub preset: Option<&'static str>,
    pub pixel: [u8; 4],
    pub size: u32,
}

#[derive(Clone)]
pub struct FakeDriver {
    custom: bool,
    persistence: Arc<Mutex<sc_app_icon::AppIconPersistence>>,
    fail_next: Arc<Mutex<Option<String>>>,
    applied: Arc<Mutex<Vec<Applied>>>,
    count: watch::Sender<usize>,
}

impl FakeDriver {
    pub fn new(custom: bool) -> Self {
        Self {
            custom,
            persistence: Arc::new(Mutex::new(sc_app_icon::AppIconPersistence::Persistent)),
            fail_next: Arc::default(),
            applied: Arc::default(),
            count: watch::Sender::new(0),
        }
    }

    pub fn set_persistence(&self, persistence: sc_app_icon::AppIconPersistence) {
        *self.persistence.lock().unwrap() = persistence;
    }

    pub fn fail_next(&self, msg: &str) {
        *self.fail_next.lock().unwrap() = Some(msg.to_owned());
    }

    pub fn applied(&self) -> Vec<Applied> {
        self.applied.lock().unwrap().clone()
    }

    pub async fn wait(&self, count: usize) {
        let mut rx = self.count.subscribe();
        tokio::time::timeout(LIMIT, rx.wait_for(|seen| *seen >= count))
            .await
            .expect("the driver was not called in time")
            .unwrap();
    }
}

impl AppIconDriver for FakeDriver {
    fn allows_custom(&self) -> bool {
        self.custom
    }

    fn persistence(&self) -> sc_app_icon::AppIconPersistence {
        *self.persistence.lock().unwrap()
    }

    fn apply(&self, icon: &Icon) -> Result<(), String> {
        if let Some(err) = self.fail_next.lock().unwrap().take() {
            return Err(err);
        }
        let image = icon.image();
        let (cx, cy) = (image.width() / 2, image.height() / 2);
        let mut applied = self.applied.lock().unwrap();
        applied.push(Applied {
            preset: icon.preset(),
            pixel: image.get_pixel(cx, cy).0,
            size: image.width(),
        });
        self.count.send_replace(applied.len());
        Ok(())
    }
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

pub struct Harness {
    pub app: App,
    pub icon: AppIcon,
    pub settings: SettingsHandle,
    pub driver: FakeDriver,
    pub picker: ScriptedPicker,
    pub data: PathBuf,
}

impl Harness {
    pub fn start(root: &Path, custom: bool) -> Self {
        let driver = FakeDriver::new(custom);
        let picker = ScriptedPicker::default();
        let data = root.join("data");
        let config = Config {
            version: "0.1.0".into(),
            data_dir: data.clone(),
            cache_dir: root.join("cache"),
        };
        let ports = Ports {
            window: Arc::new(NoWindow),
            opener: Arc::new(NoOpener),
            picker: Arc::new(picker.clone()),
        };
        let store = Store::new(root.join("state"), tokio::runtime::Handle::current())
            .with_throttle(Duration::from_millis(20));
        let mut builder = App::builder(config, tokio::runtime::Handle::current(), ports);
        let settings = sc_settings::register(&mut builder, &store, None).unwrap();
        let icon = sc_app_icon::register(
            &mut builder,
            Deps {
                settings: settings.clone(),
                driver: Arc::new(driver.clone()),
            },
        );
        Self {
            app: builder.build(),
            icon,
            settings,
            driver,
            picker,
            data,
        }
    }

    pub async fn call(&self, method: &str, args: Value) -> Result<Value, RpcError> {
        self.app.dispatch(method, args).await
    }

    pub fn state(&self) -> Value {
        let snapshot = self.app.snapshot(&["app_icon.state".to_owned()]);
        snapshot.slices[0].value.as_ref().clone()
    }

    pub async fn serve(&self, path: &str) -> (u16, Vec<(String, String)>, Vec<u8>) {
        let request = Request {
            path: path.to_owned(),
            ..Request::default()
        };
        let Response {
            status,
            headers,
            body,
        } = self.app.serve("app_icon", request).await;
        let Body::Bytes(bytes) = body else {
            panic!("the route streams");
        };
        (status, headers, bytes.to_vec())
    }

    pub async fn stop(self) {
        self.settings.flush().await.unwrap();
    }
}

pub async fn wait_change(
    rx: &mut tokio::sync::broadcast::Receiver<Change>,
    key: &str,
    done: impl Fn(&Value) -> bool,
) {
    let wait = async {
        loop {
            if let Ok(Change::Slice(slice)) = rx.recv().await
                && &*slice.key == key
                && done(&slice.value)
            {
                return;
            }
        }
    };
    tokio::time::timeout(LIMIT, wait)
        .await
        .expect("the slice did not change in time");
}

pub fn write_picture(dir: &Path, name: &str, width: u32, height: u32) -> PathBuf {
    let picture = RgbaImage::from_pixel(width, height, Rgba([255, 0, 0, 255]));
    let path = dir.join(name);
    picture.save(&path).unwrap();
    path
}

pub fn write_legacy(root: &Path, state: Value) {
    let data = root.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let raw = serde_json::to_vec(&json!({ "state": state, "version": 27 })).unwrap();
    std::fs::write(data.join("sc-settings.json"), raw).unwrap();
}
