use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use sc_audio::StepConfig;
use sc_audio::master::Reference;

pub const RATE: u32 = 44_100;
pub const STEP: StepConfig = StepConfig {
    channels: 2,
    sample_rate: RATE,
    buffer_frames: 512,
    latency_frames: 0,
    jitter_ms: 0,
};

pub fn wav(seconds: f32, frequency: f32, amplitude: f32) -> Vec<u8> {
    let frames = (RATE as f32 * seconds) as usize;
    let data_len = (frames * 4) as u32;
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend(b"RIFF");
    bytes.extend((36 + data_len).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(RATE.to_le_bytes());
    bytes.extend((RATE * 4).to_le_bytes());
    bytes.extend(4u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(data_len.to_le_bytes());
    for frame in 0..frames {
        let value = (frame as f32 / RATE as f32 * frequency * TAU).sin() * amplitude;
        let sample = (value * i16::MAX as f32) as i16;
        bytes.extend(sample.to_le_bytes());
        bytes.extend(sample.to_le_bytes());
    }
    bytes
}

pub fn join_wav(first: &[u8], second: &[u8]) -> Vec<u8> {
    let mut data = first[44..].to_vec();
    data.extend(&second[44..]);
    let mut bytes = first[..44].to_vec();
    bytes[4..8].copy_from_slice(&(36 + data.len() as u32).to_le_bytes());
    bytes[40..44].copy_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend(data);
    bytes
}

pub fn drain(reference: &mut Reference) {
    let mut scratch = [0.0f32; 4096];
    while reference.read(&mut scratch) > 0 {}
}

pub async fn measure_rms(reference: &mut Reference, skip: usize, count: usize) -> f32 {
    let mut got = 0usize;
    let mut sum_sq = 0.0f64;
    let mut buf = [0.0f32; 2048];
    let deadline = Instant::now() + Duration::from_secs(10);
    while got < skip + count {
        let n = reference.read(&mut buf);
        if n > 0 {
            for &sample in &buf[..n] {
                if got >= skip && got < skip + count {
                    sum_sq += f64::from(sample) * f64::from(sample);
                }
                got += 1;
            }
        } else {
            assert!(Instant::now() < deadline, "timed out reading audio frames");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
    (sum_sq / count as f64).sqrt() as f32
}

pub async fn wait_rms(
    reference: &mut Reference,
    count: usize,
    label: &str,
    pred: impl Fn(f32) -> bool,
) -> f32 {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut last = 0.0;
    while Instant::now() < deadline {
        last = measure_rms(reference, 0, count).await;
        if pred(last) {
            return last;
        }
    }
    panic!("timed out waiting for {label} (last rms {last})");
}
