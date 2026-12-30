use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use sc_cache::Decryptor;

const WAV_RATE: u32 = 22_050;

pub struct AudioFixtures {
    pub m4a_faststart: Vec<u8>,
    pub m4a_moov_end: Vec<u8>,
    pub mp3_128k: Vec<u8>,
    pub ogg_opus: Vec<u8>,
    pub hls_init: Vec<u8>,
    pub hls_segments: Vec<Vec<u8>>,
    pub m4a_faststart_secs: f64,
    pub m4a_moov_end_secs: f64,
    pub mp3_secs: f64,
    pub opus_secs: f64,
    pub hls_secs: f64,
    pub used_ffmpeg: bool,
}

static FIXTURES: OnceLock<AudioFixtures> = OnceLock::new();

pub fn fixtures() -> &'static AudioFixtures {
    FIXTURES.get_or_init(build_fixtures)
}

fn find_ffmpeg() -> Option<PathBuf> {
    if let Ok(home) = std::env::var("HOME") {
        let desktop =
            PathBuf::from(home).join("Library/Caches/com.soundcloud.desktop/ffmpeg/ffmpeg");
        if desktop.is_file() {
            return Some(desktop);
        }
    }
    Command::new("ffmpeg")
        .arg("-version")
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|_| PathBuf::from("ffmpeg"))
}

fn run_ffmpeg(ffmpeg: &Path, dir: &Path, args: &[&str]) -> bool {
    Command::new(ffmpeg)
        .current_dir(dir)
        .args(args)
        .output()
        .ok()
        .is_some_and(|out| out.status.success())
}

fn build_fixtures() -> AudioFixtures {
    if let Some(ffmpeg) = find_ffmpeg()
        && let Some(built) = build_with_ffmpeg(&ffmpeg)
    {
        return built;
    }
    build_fallback()
}

fn build_with_ffmpeg(ffmpeg: &Path) -> Option<AudioFixtures> {
    let dir = tempfile::tempdir().ok()?;
    let fast_path = dir.path().join("faststart.m4a");
    let end_path = dir.path().join("moov_end.m4a");
    let mp3_path = dir.path().join("track.mp3");
    let opus_path = dir.path().join("track.ogg");
    let hls_dir = dir.path().join("hls");
    std::fs::create_dir_all(&hls_dir).ok()?;

    let fast_str = fast_path.to_str()?;
    let end_str = end_path.to_str()?;
    let mp3_str = mp3_path.to_str()?;
    let opus_str = opus_path.to_str()?;
    let seg_pattern = hls_dir.join("seg%d.m4s");
    let playlist = hls_dir.join("index.m3u8");
    let seg_str = seg_pattern.to_str()?;
    let play_str = playlist.to_str()?;

    let ok_fast = run_ffmpeg(
        ffmpeg,
        &hls_dir,
        &[
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=44100:duration=90",
            "-ac",
            "2",
            "-c:a",
            "aac",
            "-b:a",
            "160k",
            "-movflags",
            "+faststart",
            fast_str,
        ],
    );
    let ok_end = run_ffmpeg(
        ffmpeg,
        &hls_dir,
        &[
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=330:sample_rate=44100:duration=60",
            "-ac",
            "2",
            "-c:a",
            "aac",
            "-b:a",
            "160k",
            end_str,
        ],
    );
    let ok_mp3 = run_ffmpeg(
        ffmpeg,
        &hls_dir,
        &[
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=523:sample_rate=44100:duration=60",
            "-ac",
            "2",
            "-c:a",
            "libmp3lame",
            "-b:a",
            "128k",
            mp3_str,
        ],
    );
    let ok_opus = run_ffmpeg(
        ffmpeg,
        &hls_dir,
        &[
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=392:sample_rate=48000:duration=60",
            "-ac",
            "2",
            "-c:a",
            "libopus",
            "-b:a",
            "128k",
            opus_str,
        ],
    );
    let ok_hls = run_ffmpeg(
        ffmpeg,
        &hls_dir,
        &[
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=44100:duration=30",
            "-ac",
            "2",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            "-f",
            "hls",
            "-hls_time",
            "5",
            "-hls_playlist_type",
            "vod",
            "-hls_segment_type",
            "fmp4",
            "-hls_fmp4_init_filename",
            "init.mp4",
            "-hls_segment_filename",
            seg_str,
            play_str,
        ],
    );
    if !(ok_fast && ok_end && ok_mp3 && ok_opus && ok_hls) {
        return None;
    }

    let hls_init = std::fs::read(hls_dir.join("init.mp4")).ok()?;
    let mut hls_segments = Vec::new();
    for idx in 0..32 {
        let seg = hls_dir.join(format!("seg{idx}.m4s"));
        if !seg.is_file() {
            break;
        }
        hls_segments.push(std::fs::read(seg).ok()?);
    }
    if hls_segments.len() < 3 {
        return None;
    }

    Some(AudioFixtures {
        m4a_faststart: std::fs::read(fast_path).ok()?,
        m4a_moov_end: std::fs::read(end_path).ok()?,
        mp3_128k: std::fs::read(mp3_path).ok()?,
        ogg_opus: std::fs::read(opus_path).ok()?,
        hls_init,
        hls_segments,
        m4a_faststart_secs: 90.0,
        m4a_moov_end_secs: 60.0,
        mp3_secs: 60.0,
        opus_secs: 60.0,
        hls_secs: 30.0,
        used_ffmpeg: true,
    })
}

fn build_fallback() -> AudioFixtures {
    let long = wav_bytes(36.0, 440.0);
    let mid = wav_bytes(22.0, 330.0);
    let (hls_init, hls_segments) = split_wav_segments(&wav_bytes(18.0, 440.0), 6);
    AudioFixtures {
        m4a_faststart: long,
        m4a_moov_end: mid.clone(),
        mp3_128k: mid.clone(),
        ogg_opus: mid,
        hls_init,
        hls_segments,
        m4a_faststart_secs: 36.0,
        m4a_moov_end_secs: 22.0,
        mp3_secs: 22.0,
        opus_secs: 22.0,
        hls_secs: 18.0,
        used_ffmpeg: false,
    }
}

fn split_wav_segments(wav: &[u8], count: usize) -> (Vec<u8>, Vec<Vec<u8>>) {
    let header = wav[..44].to_vec();
    let pcm = &wav[44..];
    let step = (pcm.len() / count).max(8192);
    let mut segs = Vec::new();
    let mut offset = 0;
    while offset < pcm.len() {
        let end = (offset + step).min(pcm.len());
        segs.push(pcm[offset..end].to_vec());
        offset = end;
    }
    (header, segs)
}

pub fn wav_bytes(seconds: f32, freq: f32) -> Vec<u8> {
    let frames = (WAV_RATE as f32 * seconds) as usize;
    let data_len = (frames * 2) as u32;
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend(b"RIFF");
    bytes.extend((36 + data_len).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(WAV_RATE.to_le_bytes());
    bytes.extend((WAV_RATE * 2).to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(data_len.to_le_bytes());
    for frame in 0..frames {
        let value = (frame as f32 / WAV_RATE as f32 * freq * TAU).sin() * 0.25;
        bytes.extend(((value * i16::MAX as f32) as i16).to_le_bytes());
    }
    bytes
}

pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn xor_encrypt(data: &[u8], key: &[u8; 16]) -> Vec<u8> {
    data.iter()
        .enumerate()
        .map(|(idx, byte)| byte ^ key[idx % key.len()])
        .collect()
}

pub struct XorDecryptor;

impl Decryptor for XorDecryptor {
    fn decrypt_segment(&self, segment: &[u8], key: &[u8; 16]) -> Result<Vec<u8>, String> {
        Ok(xor_encrypt(segment, key))
    }
}
