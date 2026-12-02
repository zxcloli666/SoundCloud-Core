mod cpal_host;
mod devices;
mod open;
#[cfg(target_os = "linux")]
mod pactl;
mod silent;
mod sink;
mod thread;

use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use tokio::sync::broadcast;

use crate::event::Event;
use crate::master::Master;

pub use devices::{OutputDevice, current_default_output, list_devices, route};
#[cfg(target_os = "linux")]
pub use pactl::watch;
pub use thread::spawn;

pub enum Command {
    SwitchDevice {
        name: Option<String>,
        reply: Sender<Result<(), String>>,
    },
    Reconnect,
    Shutdown,
}

pub struct Handles {
    pub commands: Sender<Command>,
    pub events: broadcast::Sender<Event>,
    pub error_flag: Arc<AtomicBool>,
    pub reconnected: Arc<AtomicBool>,
    pub follow_default_output: Arc<AtomicBool>,
    pub active_output: Arc<Mutex<Option<String>>>,
    pub master: Arc<Master>,
    pub silent: bool,
}
