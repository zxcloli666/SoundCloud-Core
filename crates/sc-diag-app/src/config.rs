use std::path::PathBuf;
use std::time::Duration;

use sc_api::Api;
use sc_auth::Auth;
use sc_cache::Cache;
use sc_net::Net;
use sc_netcheck::NetCheck;
use sc_settings::SettingsHandle;

use crate::flush::{FLUSH_INTERVAL, UPLOAD_TIMEOUT};
use crate::log_sink::LogSink;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppMeta {
    pub version: String,
    pub os: String,
    pub os_version: String,
    pub arch: String,
    pub install: String,
}

#[derive(Clone)]
pub struct DiagConfig {
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
    pub downloads_dir: Option<PathBuf>,
    pub app: AppMeta,
    pub log_sink: Option<LogSink>,
    pub flush_interval: Duration,
    pub upload_timeout: Duration,
}

impl DiagConfig {
    pub fn new(data_dir: PathBuf, log_dir: PathBuf, app: AppMeta) -> Self {
        Self {
            data_dir,
            log_dir,
            downloads_dir: None,
            app,
            log_sink: None,
            flush_interval: FLUSH_INTERVAL,
            upload_timeout: UPLOAD_TIMEOUT,
        }
    }
}

pub struct DiagDeps {
    pub net: Net,
    pub api: Api,
    pub auth: Auth,
    pub settings: SettingsHandle,
    pub netcheck: Option<NetCheck>,
    pub cache: Option<Cache>,
}
