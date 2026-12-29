use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, TryLockError};

const IEEE_FLOAT_FORMAT: u16 = 3;

struct ActiveWav {
    file: File,
    path: PathBuf,
    sample_rate: u32,
    channels: u16,
    written_samples: u64,
    max_samples: u64,
}

pub struct WavTap {
    enabled: AtomicBool,
    writer: Mutex<Option<ActiveWav>>,
}

impl Default for WavTap {
    fn default() -> Self {
        Self::new()
    }
}

impl WavTap {
    pub fn new() -> Self {
        Self {
            enabled: AtomicBool::new(false),
            writer: Mutex::new(None),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn start(
        &self,
        path: impl AsRef<Path>,
        sample_rate: u32,
        channels: u16,
        max_secs: f32,
    ) -> io::Result<()> {
        let path = path.as_ref().to_path_buf();
        let mut file = File::create(&path)?;
        write_wav_header(&mut file, sample_rate, channels, 0)?;
        let max_samples =
            ((sample_rate as f64) * (channels as f64) * (max_secs.max(0.1) as f64)) as u64;
        let mut slot = self.writer.lock().unwrap_or_else(|e| {
            self.writer.clear_poison();
            e.into_inner()
        });
        *slot = Some(ActiveWav {
            file,
            path,
            sample_rate,
            channels,
            written_samples: 0,
            max_samples,
        });
        self.enabled.store(true, Ordering::Release);
        Ok(())
    }

    pub fn write_samples(&self, samples: &[f32]) {
        if !self.enabled.load(Ordering::Acquire) || samples.is_empty() {
            return;
        }
        let mut slot = match self.writer.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(e)) => {
                self.writer.clear_poison();
                e.into_inner()
            }
            Err(TryLockError::WouldBlock) => return,
        };
        let Some(active) = slot.as_mut() else {
            self.enabled.store(false, Ordering::Release);
            return;
        };
        let count = active
            .max_samples
            .saturating_sub(active.written_samples)
            .min(samples.len() as u64) as usize;
        if count > 0 {
            let mut bytes = Vec::with_capacity(count * 4);
            for &sample in &samples[..count] {
                bytes.extend_from_slice(&sample.to_le_bytes());
            }
            if active.file.write_all(&bytes).is_ok() {
                active.written_samples += count as u64;
            }
        }
        if active.written_samples >= active.max_samples {
            if let Some(done) = slot.take() {
                let _ = finalize(done);
            }
            self.enabled.store(false, Ordering::Release);
        }
    }

    pub fn stop(&self) -> io::Result<Option<PathBuf>> {
        self.enabled.store(false, Ordering::Release);
        let active = self
            .writer
            .lock()
            .unwrap_or_else(|e| {
                self.writer.clear_poison();
                e.into_inner()
            })
            .take();
        match active {
            Some(done) => {
                let path = done.path.clone();
                finalize(done)?;
                Ok(Some(path))
            }
            None => Ok(None),
        }
    }
}

fn finalize(mut active: ActiveWav) -> io::Result<()> {
    let data_bytes = active
        .written_samples
        .saturating_mul(4)
        .min(u32::MAX as u64) as u32;
    active.file.seek(SeekFrom::Start(0))?;
    write_wav_header(
        &mut active.file,
        active.sample_rate,
        active.channels,
        data_bytes,
    )?;
    active.file.flush()
}

fn write_wav_header(
    out: &mut impl Write,
    sample_rate: u32,
    channels: u16,
    data_bytes: u32,
) -> io::Result<()> {
    let bits_per_sample: u16 = 32;
    let block_align = channels.saturating_mul(bits_per_sample / 8);
    let byte_rate = sample_rate.saturating_mul(u32::from(block_align));
    let riff_size = 36u32.saturating_add(data_bytes);

    out.write_all(b"RIFF")?;
    out.write_all(&riff_size.to_le_bytes())?;
    out.write_all(b"WAVE")?;
    out.write_all(b"fmt ")?;
    out.write_all(&16u32.to_le_bytes())?;
    out.write_all(&IEEE_FLOAT_FORMAT.to_le_bytes())?;
    out.write_all(&channels.to_le_bytes())?;
    out.write_all(&sample_rate.to_le_bytes())?;
    out.write_all(&byte_rate.to_le_bytes())?;
    out.write_all(&block_align.to_le_bytes())?;
    out.write_all(&bits_per_sample.to_le_bytes())?;
    out.write_all(b"data")?;
    out.write_all(&data_bytes.to_le_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_valid_float_wav_header_and_payload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tap.wav");
        let tap = WavTap::new();
        tap.start(&path, 48_000, 2, 1.0).unwrap();
        tap.write_samples(&[0.25, -0.25, 0.5, -0.5]);
        let saved = tap.stop().unwrap().unwrap();
        let bytes = std::fs::read(saved).unwrap();
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(bytes.len(), 44 + 16);
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 16);
    }
}
