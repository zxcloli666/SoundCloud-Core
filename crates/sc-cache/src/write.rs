use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_util::StreamExt;
use sc_net::Hop;
use tokio::fs::File;
use tokio::io::{AsyncWriteExt, BufWriter};

use crate::audio::{MIN_AUDIO_SIZE, SNIFF_LEN, is_valid_audio};
use crate::cache::Cache;
use crate::fsops::temp_file_path;
use crate::meta::{DownloadSource, Metadata, PlaybackQuality, read_meta, write_meta};
use crate::names::urn_to_filename;
use crate::progress::Reporter;

const WRITE_BUFFER: usize = 256 * 1024;
const PROGRESS_STEP: f64 = 0.01;
const UNSIZED_STEP: u64 = 32 * 1024;
const BODY_STALL: Duration = Duration::from_secs(15);

pub(crate) enum DownloadError {
    Fatal(String),
    Retryable(String),
}

async fn drop_temp(path: &Path) {
    tokio::fs::remove_file(path).await.ok();
}

async fn holds_audio(path: &Path) -> bool {
    tokio::fs::metadata(path)
        .await
        .is_ok_and(|meta| meta.len() >= MIN_AUDIO_SIZE)
}

async fn write_committed_meta(target: &Path, meta: &Metadata) {
    let mut merged = meta.clone();
    if read_meta(target).is_some_and(|existing| existing.liked) {
        merged.liked = true;
    }
    write_meta(target, &merged).await;
}

pub(crate) async fn commit(
    temp: &Path,
    target: &Path,
    meta: &Metadata,
) -> Result<PathBuf, DownloadError> {
    if holds_audio(target).await {
        drop_temp(temp).await;
        return Ok(target.to_path_buf());
    }
    let first = match tokio::fs::rename(temp, target).await {
        Ok(()) => {
            write_committed_meta(target, meta).await;
            return Ok(target.to_path_buf());
        }
        Err(error) => error,
    };
    if holds_audio(target).await {
        drop_temp(temp).await;
        return Ok(target.to_path_buf());
    }
    tokio::fs::remove_file(target).await.ok();
    match tokio::fs::rename(temp, target).await {
        Ok(()) => {
            write_committed_meta(target, meta).await;
            Ok(target.to_path_buf())
        }
        Err(second) => {
            drop_temp(temp).await;
            Err(DownloadError::Fatal(format!(
                "Cache rename failed: {first}; {second}"
            )))
        }
    }
}

impl Cache {
    pub(crate) async fn write_response(
        &self,
        target_dir: &Path,
        reporter: &Reporter,
        response: sc_net::wreq::Response,
        hop: &Hop,
        quality: PlaybackQuality,
        source: DownloadSource,
    ) -> Result<PathBuf, DownloadError> {
        let urn = reporter.urn();
        let target = target_dir.join(urn_to_filename(urn));
        let temp = temp_file_path(target_dir, urn);
        let file = File::create(&temp)
            .await
            .map_err(|error| DownloadError::Fatal(format!("Cache create failed: {error}")))?;
        let mut writer = BufWriter::with_capacity(WRITE_BUFFER, file);
        let content_length = response.content_length().unwrap_or(0);
        let mut stream = response.bytes_stream();
        let mut total = 0u64;
        let mut sniff = Vec::with_capacity(SNIFF_LEN);
        let mut emitted = -1.0f64;
        let mut reported = 0u64;
        let mut meter = self.net.relay_speed().meter(hop);

        loop {
            let next = tokio::time::timeout(BODY_STALL, meter.watch(stream.next())).await;
            let chunk = match next {
                Ok(Some(Ok(chunk))) => chunk,
                Ok(None) => break,
                Ok(Some(Err(error))) => {
                    meter.broke();
                    drop_temp(&temp).await;
                    return Err(DownloadError::Retryable(format!("body read: {error}")));
                }
                Err(_) => {
                    drop_temp(&temp).await;
                    return Err(DownloadError::Retryable(format!(
                        "body stalled after {total} bytes"
                    )));
                }
            };
            total += chunk.len() as u64;
            meter.got(chunk.len());
            if sniff.len() < SNIFF_LEN {
                let take = (SNIFF_LEN - sniff.len()).min(chunk.len());
                sniff.extend_from_slice(&chunk[..take]);
            }
            if let Err(error) = writer.write_all(&chunk).await {
                drop_temp(&temp).await;
                return Err(DownloadError::Fatal(format!("Cache write failed: {error}")));
            }
            if content_length > 0 {
                let progress = total as f64 / content_length as f64;
                if progress - emitted >= PROGRESS_STEP {
                    emitted = progress;
                    reporter.bytes(source, total, content_length);
                }
            } else if total - reported >= UNSIZED_STEP {
                reported = total;
                reporter.bytes(source, total, 0);
            }
        }
        meter.done();
        if content_length > 0 && emitted < 1.0 {
            reporter.bytes(source, total, content_length);
        }

        if let Err(error) = writer.flush().await {
            drop_temp(&temp).await;
            return Err(DownloadError::Fatal(format!("Cache flush failed: {error}")));
        }
        drop(writer);

        if !is_valid_audio(&sniff, total) {
            drop_temp(&temp).await;
            return Err(DownloadError::Fatal("Invalid audio data".into()));
        }
        commit(&temp, &target, &Metadata::fresh(quality, source)).await
    }

    pub(crate) async fn write_bytes(
        &self,
        target_dir: &Path,
        urn: &str,
        data: &[u8],
        quality: PlaybackQuality,
        source: DownloadSource,
    ) -> Result<PathBuf, DownloadError> {
        let head = &data[..SNIFF_LEN.min(data.len())];
        if !is_valid_audio(head, data.len() as u64) {
            return Err(DownloadError::Fatal("Invalid audio data".into()));
        }
        let target = target_dir.join(urn_to_filename(urn));
        let temp = temp_file_path(target_dir, urn);
        let file = File::create(&temp)
            .await
            .map_err(|error| DownloadError::Fatal(format!("Cache create failed: {error}")))?;
        let mut writer = BufWriter::with_capacity(WRITE_BUFFER, file);
        if let Err(error) = writer.write_all(data).await {
            drop_temp(&temp).await;
            return Err(DownloadError::Fatal(format!("Cache write failed: {error}")));
        }
        if let Err(error) = writer.flush().await {
            drop_temp(&temp).await;
            return Err(DownloadError::Fatal(format!("Cache flush failed: {error}")));
        }
        drop(writer);
        commit(&temp, &target, &Metadata::fresh(quality, source)).await
    }
}
