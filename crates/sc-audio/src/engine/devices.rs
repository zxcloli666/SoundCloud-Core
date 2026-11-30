use std::sync::Weak;
use std::sync::atomic::Ordering;
use std::sync::mpsc::channel;
use std::time::Duration;

use tokio::task;

use super::Engine;
use super::core::Core;
use crate::error::Error;
use crate::event::Event;
use crate::output::{self, Command, OutputDevice};

const POLL_INTERVAL: Duration = Duration::from_secs(2);

impl Engine {
    pub async fn output_devices(&self) -> Result<Vec<OutputDevice>, Error> {
        let active = self.core.active_output.lock().unwrap().clone();
        task::spawn_blocking(move || output::list_devices(active.as_deref()))
            .await
            .map_err(|error| Error::Task(error.to_string()))
    }

    pub async fn set_output_device(&self, name: Option<String>) -> Result<(), Error> {
        let engine = self.clone();
        task::spawn_blocking(move || engine.switch_output(name))
            .await
            .map_err(|error| Error::Task(error.to_string()))?
    }

    pub fn follow_default_output(&self, follow: bool) {
        let core = &self.core;
        core.follow_default_output.store(follow, Ordering::Relaxed);
        if follow {
            *core.last_known_default_output.lock().unwrap() = output::current_default_output();
        }
    }

    fn switch_output(&self, name: Option<String>) -> Result<(), Error> {
        let known_default = match name {
            Some(_) => None,
            None => output::current_default_output(),
        };
        self.swap_output(name)?;
        if known_default.is_some() {
            *self.core.last_known_default_output.lock().unwrap() = known_default;
        }
        Ok(())
    }

    fn swap_output(&self, name: Option<String>) -> Result<(), Error> {
        self.suppress_stall();
        let (reply, answer) = channel();
        self.core
            .commands
            .send(Command::SwitchDevice { name, reply })
            .map_err(|error| Error::Device(error.to_string()))?;
        let opened = answer
            .recv()
            .map_err(|error| Error::Device(format!("device switch failed: {error}")))?;
        self.reload_current_track()?;
        opened.map_err(Error::Device)
    }

    fn follow_default_change(&self) {
        let core = &self.core;
        if !core.follow_default_output.load(Ordering::Relaxed) {
            return;
        }
        let Some(current) = output::current_default_output() else {
            return;
        };
        {
            let mut known = core.last_known_default_output.lock().unwrap();
            if known.as_deref() == Some(current.as_str()) {
                return;
            }
            *known = Some(current.clone());
        }
        tracing::info!("default audio output changed to '{current}'");
        match self.swap_output(None) {
            Ok(()) => core.emit(Event::DefaultOutputChanged { name: current }),
            Err(error) => {
                tracing::warn!("failed to follow the default output: {error}");
                core.emit(error.into());
            }
        }
    }
}

pub fn watch_default_output(core: Weak<Core>) {
    std::thread::Builder::new()
        .name("audio-default-output".into())
        .spawn(move || {
            if let Some(core) = core.upgrade() {
                *core.last_known_default_output.lock().unwrap() = output::current_default_output();
            }
            loop {
                std::thread::sleep(POLL_INTERVAL);
                let Some(core) = core.upgrade() else {
                    return;
                };
                Engine { core }.follow_default_change();
            }
        })
        .ok();
}
