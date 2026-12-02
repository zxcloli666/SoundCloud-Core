use std::path::PathBuf;

use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::log_sink::{FileLogLayer, LogSink};
use crate::panic;

#[derive(Clone, Debug)]
pub struct BootConfig {
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
    pub version: String,
    pub stderr: bool,
    pub default_filter: String,
}

impl BootConfig {
    pub fn new(data_dir: PathBuf, log_dir: PathBuf, version: impl Into<String>) -> Self {
        Self {
            data_dir,
            log_dir,
            version: version.into(),
            stderr: false,
            default_filter: "info".to_string(),
        }
    }
}

pub fn boot(config: BootConfig) -> Result<LogSink, String> {
    let sink = LogSink::open(&config.log_dir)?;
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(&config.default_filter));
    let file_layer = FileLogLayer::new(sink.clone());
    if config.stderr {
        let stderr_layer = tracing_subscriber::fmt::layer().with_writer(std::io::stderr);
        let _ = tracing_subscriber::registry()
            .with(filter)
            .with(file_layer)
            .with(stderr_layer)
            .try_init();
    } else {
        let _ = tracing_subscriber::registry()
            .with(filter)
            .with(file_layer)
            .try_init();
    }
    panic::install_hook(config.data_dir, sink.clone());
    sink.write_session_banner(&config.version);
    Ok(sink)
}
