use std::path::PathBuf;

use futures_util::future::BoxFuture;
use tokio::sync::watch;

use crate::types::{ExportEffects, ExportFormat, ExportTags, TranscoderState};

pub struct ExportJob {
    pub audio: PathBuf,
    pub cover: Option<Vec<u8>>,
    pub dest: PathBuf,
    pub format: ExportFormat,
    pub tags: ExportTags,
    pub effects: Option<ExportEffects>,
}

pub trait Transcoder: Send + Sync {
    fn state(&self) -> watch::Receiver<TranscoderState>;

    fn mp3_supported(&self) -> BoxFuture<'static, bool>;

    fn to_m4a(&self, input: PathBuf, dest: PathBuf) -> BoxFuture<'static, Result<(), String>>;

    fn probe_duration_ms(&self, path: PathBuf) -> BoxFuture<'static, Option<u64>>;

    fn export(&self, job: ExportJob) -> BoxFuture<'static, Result<(), String>>;
}

pub trait Decryptor: Send + Sync {
    fn decrypt_segment(&self, segment: &[u8], key: &[u8; 16]) -> Result<Vec<u8>, String>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct CencDecryptor;

pub type BuiltInDecryptor = CencDecryptor;

impl Decryptor for CencDecryptor {
    fn decrypt_segment(&self, segment: &[u8], key: &[u8; 16]) -> Result<Vec<u8>, String> {
        sc_cenc::decrypt_cenc_segment(segment, key).map_err(|err| err.to_string())
    }
}
