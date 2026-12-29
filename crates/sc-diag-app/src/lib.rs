pub mod audio;
pub mod boot;
pub mod bundle;
mod config;
pub mod errors;
mod flush;
mod fs;
mod handle;
pub mod install;
mod listen;
pub mod log_sink;
pub mod offline;
pub mod panic;
pub mod queue;
pub mod redact;
pub mod rpc;
pub mod session;

use sc_app::Builder;

pub use boot::{BootConfig, boot};
pub use config::{AppMeta, DiagConfig, DiagDeps};
pub use errors::{ErrorInput, ErrorRing, RING_CAPACITY};
pub use flush::{FLUSH_INTERVAL, NETCHECK_AGE, UPLOAD_TIMEOUT};
pub use handle::DiagHandle;
pub use log_sink::{FileLogLayer, LOG_FILE_NAME, LogSink, MAX_LOG_BYTES, ROTATED_FILE_NAME};
pub use queue::{Delivery, FLUSH_AT, MAX_PER_POST, QUEUE_CAPACITY, QUEUE_FILE, Queue};
pub use redact::{cut, redact, sanitize_line};
pub use rpc::{
    DiagErrorArgs, DiagErrorKind, DiagInfo, DiagLogArgs, DiagLogLevel, DiagReportResult,
    DiagSendArgs, DiagTrigger, INFO_KEY,
};

pub fn register(
    app: &mut Builder,
    config: DiagConfig,
    deps: DiagDeps,
) -> Result<DiagHandle, String> {
    let initial = DiagInfo {
        log_dir: config.log_dir.to_string_lossy().into_owned(),
        log_file: config
            .log_dir
            .join(LOG_FILE_NAME)
            .to_string_lossy()
            .into_owned(),
        last_saved_file: None,
    };
    let slice = app.slice(INFO_KEY, initial);
    let runtime = app.runtime().clone();
    let bus = app.store().bus().clone();
    let handle = DiagHandle::start(config, deps, &runtime, &bus, Some(slice))?;
    app.provide(handle.clone());
    rpc::register_methods(app);
    Ok(handle)
}
