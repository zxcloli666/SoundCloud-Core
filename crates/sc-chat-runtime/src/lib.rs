mod auth;
mod blocked;
mod bringup;
mod caps;
mod clock;
mod config;
mod drive;
mod expiry;
mod halt;
mod keys;
mod lifecycle;
mod limit;
mod local;
mod plain;
mod reset;
mod retry;
mod runtime;
mod session;
mod signals;
mod status;
mod tap;
mod vault;
mod visible;
mod wake;
mod wipe;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, RwLock};

use sc_chat::Clock;
use sc_chat::api::wire::RegisterDevice;
use sc_chat::api::{Api, Exchange};
use tokio::runtime::Handle;

use session::Session;
use signals::Signals;
use status::StatusCell;
use tap::Tap;
use wipe::Keys;

pub use clock::SystemClock;
pub use config::config_of;
pub use limit::DeviceLimit;
pub use local::{Core, DATABASE, database_path};
pub use plain::PlainVault;
pub use reset::{ResetPlan, choose_plan};
pub use runtime::{Parts, Runtime};
pub use status::Status;
pub use vault::Vault;

struct Inner {
    rt: Handle,
    dir: PathBuf,
    device: RegisterDevice,
    clock: Arc<dyn Clock>,
    api: Arc<Api>,
    exchange: Arc<dyn Exchange>,
    vault: Arc<dyn Vault>,
    tap: Arc<Tap>,
    status: Arc<StatusCell>,
    signals: Signals,
    session: Session,
    visible: AtomicBool,
    lifecycle: tokio::sync::Mutex<()>,
    core: RwLock<Option<Arc<Core>>>,
}
