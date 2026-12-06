mod clock;
mod core;
#[cfg(test)]
mod device_tests;
mod devices;
mod load;
#[cfg(test)]
mod seek_tests;
mod settings;
mod supervisor;
#[cfg(test)]
mod switch_seek_tests;
#[cfg(test)]
mod tests;
mod transport;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use tokio::sync::broadcast;

use crate::analyser::Frame;
use crate::event::Event;
use crate::master::Master;
use crate::output::{self, Handles};
use crate::preview::Preview;
use core::{EVENT_BACKLOG, Parts};

pub(crate) use core::Core;
pub use load::{LoadOptions, Loaded};
pub(crate) use supervisor::TICK;

#[derive(Clone, Debug, Default)]
pub struct EngineConfig {
    pub cache_dir: Option<PathBuf>,
    pub silent: bool,
}

#[derive(Clone)]
pub struct Engine {
    core: Arc<Core>,
}

impl Engine {
    pub fn start(config: EngineConfig) -> Self {
        let (commands, command_rx) = std::sync::mpsc::channel();
        let (events, _) = broadcast::channel(EVENT_BACKLOG);
        let device_error = Arc::new(AtomicBool::new(false));
        let device_reconnected = Arc::new(AtomicBool::new(false));
        let follow_default_output = Arc::new(AtomicBool::new(true));
        let active_output = Arc::new(Mutex::new(None));
        let master = Master::new();

        let mixer = output::spawn(
            Handles {
                commands: commands.clone(),
                events: events.clone(),
                error_flag: device_error.clone(),
                reconnected: device_reconnected.clone(),
                follow_default_output: follow_default_output.clone(),
                active_output: active_output.clone(),
                master: master.clone(),
                silent: config.silent,
            },
            command_rx,
        );

        let core = Arc::new(Core::new(Parts {
            mixer,
            commands,
            events,
            device_error,
            device_reconnected,
            follow_default_output,
            active_output,
            master,
            cache_dir: config.cache_dir,
            silent: config.silent,
        }));
        supervisor::spawn(Arc::downgrade(&core));
        if !config.silent {
            devices::watch_default_output(Arc::downgrade(&core));
        }
        Self { core }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.core.events.subscribe()
    }

    pub fn subscribe_spectrum(&self) -> broadcast::Receiver<Frame> {
        self.core.spectrum.subscribe()
    }

    pub fn spectrum_running(&self) -> bool {
        self.core
            .analyser
            .enabled
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn preview(&self) -> Preview {
        Preview::new(self.core.clone())
    }

    pub fn master(&self) -> Arc<Master> {
        self.core.master.clone()
    }
}
