use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum CaptureSource {
    #[default]
    System,
    Mic,
    File,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct CaptureCaps {
    pub mic: bool,
    pub system_audio: bool,
    pub system_audio_needs_permission: bool,
}

#[derive(Debug, Clone)]
pub struct PcmChunk {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub channels: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CaptureError {
    #[error("capture permission denied")]
    PermissionDenied,
    #[error("capture source is unavailable")]
    Unavailable,
    #[error("audio input device not found")]
    NoDevice,
    #[error("{0}")]
    Other(String),
}

#[async_trait]
pub trait CaptureStream: Send {
    async fn next(&mut self) -> Option<PcmChunk>;
}

pub struct ChannelCaptureStream {
    rx: mpsc::Receiver<PcmChunk>,
}

impl ChannelCaptureStream {
    pub fn new(rx: mpsc::Receiver<PcmChunk>) -> Self {
        Self { rx }
    }
}

#[async_trait]
impl CaptureStream for ChannelCaptureStream {
    async fn next(&mut self) -> Option<PcmChunk> {
        self.rx.recv().await
    }
}

pub trait AudioCapturePort: Send + Sync {
    fn capabilities(&self) -> CaptureCaps;
    fn open(&self, source: CaptureSource) -> Result<Box<dyn CaptureStream>, CaptureError>;
    fn open_settings(&self, kind: CaptureSource) -> Result<(), CaptureError>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NoCapturePort;

impl AudioCapturePort for NoCapturePort {
    fn capabilities(&self) -> CaptureCaps {
        CaptureCaps::default()
    }

    fn open(&self, _source: CaptureSource) -> Result<Box<dyn CaptureStream>, CaptureError> {
        Err(CaptureError::Unavailable)
    }

    fn open_settings(&self, _kind: CaptureSource) -> Result<(), CaptureError> {
        Err(CaptureError::Unavailable)
    }
}
