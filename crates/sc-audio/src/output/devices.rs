use cpal::traits::{DeviceTrait, HostTrait};
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OutputDevice {
    pub name: String,
    pub description: String,
    pub is_default: bool,
    pub is_active: bool,
}

pub fn list_devices(active_output: Option<&str>, follows_default: bool) -> Vec<OutputDevice> {
    #[cfg(target_os = "linux")]
    if let Some(sinks) = super::pactl::sinks() {
        return sinks
            .into_iter()
            .map(|(name, description)| {
                let is_default = super::pactl::default_sink().as_deref() == Some(name.as_str());
                OutputDevice {
                    is_active: is_default && !follows_default,
                    is_default,
                    name,
                    description,
                }
            })
            .collect();
    }
    let _ = follows_default;
    list_cpal(active_output)
}

fn list_cpal(active_output: Option<&str>) -> Vec<OutputDevice> {
    let default_id = cpal_default_output();
    let Ok(devices) = cpal::default_host().output_devices() else {
        return Vec::new();
    };
    devices
        .filter_map(|device| {
            let id = device.id().ok()?.to_string();
            let description = device
                .description()
                .ok()
                .map(|desc| desc.name().to_string())
                .unwrap_or_else(|| id.clone());
            Some(OutputDevice {
                is_default: default_id.as_deref() == Some(id.as_str()),
                is_active: active_output == Some(id.as_str()),
                name: id,
                description,
            })
        })
        .collect()
}

pub fn current_default_output() -> Option<String> {
    #[cfg(target_os = "linux")]
    if let Some(sink) = super::pactl::default_sink() {
        return Some(sink);
    }
    cpal_default_output()
}

fn cpal_default_output() -> Option<String> {
    cpal::default_host()
        .default_output_device()
        .and_then(|device| device.id().ok())
        .map(|id| id.to_string())
}

pub fn route(name: Option<String>) -> Result<Option<String>, String> {
    #[cfg(target_os = "linux")]
    if let Some(sink) = &name {
        return match super::pactl::set_default_sink(sink) {
            Some(true) => Ok(None),
            Some(false) => Err(format!("pactl could not route to '{sink}'")),
            None => Ok(name),
        };
    }
    Ok(name)
}
