mod auth;
mod blocked;
mod bounds;
mod bringup;
mod calls;
mod caps;
mod clock;
mod config;
mod drive;
mod expiry;
mod halt;
mod hook;
mod keys;
mod lifecycle;
mod limit;
mod local;
mod login;
mod plain;
mod reset;
mod retry;
mod runtime;
mod sent;
mod session;
mod signals;
mod status;
mod tap;
mod vault;
mod visible;
mod wake;
mod watch;
mod wipe;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Mutex, RwLock};

use sc_chat::Clock;
use sc_chat::api::wire::RegisterDevice;
use sc_chat::api::{Api, Exchange};
use tokio::runtime::Handle;

use hook::Hooks;
use login::{Lane, Nodes};
use sent::Sent;
use session::{Seen, Session};
use signals::Signals;
use status::StatusCell;
use tap::Tap;
use watch::PublicWatch;
use wipe::Keys;

pub use bounds::{
    CARDS_MAX, COMMENT_MAX, EMBEDS_DEFAULT, EMBEDS_MAX, EMOJI_MAX_BYTES, HISTORY_MAX, LIST_MAX,
    LOG_MAX, OPEN_PAGE, PEOPLE_MAX, SEARCH_MAX,
};
pub use calls::{PublicLog, PublicLogEntry, check_text, compose_post, mentions};
pub use clock::SystemClock;
pub use config::config_of;
pub use hook::BeforeWipe;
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
    lane: Lane,
    nodes: Nodes,
    solving: AtomicUsize,
    sent: Sent,
    public: PublicWatch,
    api: Arc<Api>,
    exchange: Arc<dyn Exchange>,
    vault: Arc<dyn Vault>,
    tap: Arc<Tap>,
    status: Arc<StatusCell>,
    signals: Signals,
    session: Session,
    visible: AtomicBool,
    lifecycle: tokio::sync::Mutex<()>,
    turn: Mutex<Option<Seen>>,
    hooks: Hooks,
    core: RwLock<Option<Arc<Core>>>,
}
