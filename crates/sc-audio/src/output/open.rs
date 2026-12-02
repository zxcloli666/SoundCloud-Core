use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use cpal::traits::{DeviceTrait, HostTrait};
use rodio::stream::DeviceSinkError;

use super::sink::{self, DeviceSink, SinkConfig};
use super::{Command, Handles};
use crate::event::Event;

#[cfg(target_os = "linux")]
const LINUX_BUFFER_FRAMES: u32 = 4096;

pub fn open_device_sink(device_id: Option<&str>, handles: &Handles) -> Result<DeviceSink, String> {
    let failed = Arc::new(AtomicBool::new(false));
    let commands = handles.commands.clone();
    let events = handles.events.clone();
    let error_flag = handles.error_flag.clone();
    let on_error = move |error: cpal::StreamError| {
        if error == cpal::StreamError::BufferUnderrun {
            tracing::debug!("audio stream error: {error}");
            return;
        }
        tracing::error!("audio stream error: {error}");
        error_flag.store(true, Ordering::Relaxed);
        if !failed.swap(true, Ordering::Relaxed) {
            events.send(Event::DeviceLost).ok();
            commands.send(Command::Reconnect).ok();
        }
    };

    if let Some(id) = device_id {
        let devices = cpal::default_host().output_devices().ok();
        let device = devices
            .into_iter()
            .flatten()
            .find(|device| device.id().ok().map(|id| id.to_string()).as_deref() == Some(id));
        return match device {
            Some(device) => open_sink(device, handles, on_error)
                .map_err(|error| format!("Failed to open device '{id}': {error}")),
            None => Err(format!("Device '{id}' not found")),
        };
    }

    let opened = cpal::default_host()
        .default_output_device()
        .ok_or(DeviceSinkError::NoDevice)
        .and_then(|device| open_sink(device, handles, on_error.clone()));
    #[cfg(target_os = "linux")]
    let opened = opened.or_else(|error| open_sound_server_sink(handles, on_error).ok_or(error));
    opened.map_err(|error| format!("No audio output: {error}"))
}

#[cfg(target_os = "linux")]
fn open_sound_server_sink<E>(handles: &Handles, on_error: E) -> Option<DeviceSink>
where
    E: FnMut(cpal::StreamError) + Send + Clone + 'static,
{
    cpal::default_host()
        .output_devices()
        .ok()?
        .filter(|device| {
            device
                .description()
                .is_ok_and(|desc| matches!(desc.driver(), Some("pipewire" | "pulse")))
        })
        .find_map(|device| open_sink(device, handles, on_error.clone()).ok())
}

fn open_sink<E>(
    device: cpal::Device,
    handles: &Handles,
    on_error: E,
) -> Result<DeviceSink, DeviceSinkError>
where
    E: FnMut(cpal::StreamError) + Send + Clone + 'static,
{
    let config = sink::device_config(&device)?;
    if let Some(tuned) = tuned_config(config)
        && let Ok(sink) = sink::open(&device, tuned, &handles.master, on_error.clone())
    {
        return Ok(sink);
    }
    sink::open(&device, config, &handles.master, on_error)
}

#[cfg(target_os = "linux")]
fn tuned_config(config: SinkConfig) -> Option<SinkConfig> {
    Some(SinkConfig {
        buffer_size: cpal::BufferSize::Fixed(LINUX_BUFFER_FRAMES),
        ..config
    })
}

#[cfg(windows)]
fn tuned_config(config: SinkConfig) -> Option<SinkConfig> {
    (config.channels > 2).then_some(SinkConfig {
        channels: 2,
        ..config
    })
}

#[cfg(not(any(target_os = "linux", windows)))]
fn tuned_config(_config: SinkConfig) -> Option<SinkConfig> {
    None
}
