#![allow(dead_code)]

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_app::testing::ScriptedPicker;
use sc_app::{App, Change, Config, Opener, PortError, Ports, Window};
use sc_local::{Deps, Local};
use sc_store::Store;
use serde_json::Value;
use tempfile::TempDir;
use tokio::time::timeout;

#[derive(Default)]
pub struct TestWindow;

impl Window for TestWindow {
    fn minimize(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn toggle_maximize(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn close(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn start_drag(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn set_fullscreen(&self, _: bool) -> Result<(), PortError> {
        Ok(())
    }
    fn is_fullscreen(&self) -> Result<bool, PortError> {
        Ok(false)
    }
}

#[derive(Clone, Default)]
pub struct RecordingOpener {
    revealed: Arc<Mutex<Vec<PathBuf>>>,
}

impl RecordingOpener {
    pub fn revealed(&self) -> Vec<PathBuf> {
        self.revealed.lock().unwrap().clone()
    }
}

impl Opener for RecordingOpener {
    fn open_url(&self, _: &str) -> Result<(), PortError> {
        Ok(())
    }

    fn reveal_path(&self, path: &Path) -> Result<(), PortError> {
        self.revealed.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
}

pub struct Rig {
    pub app: App,
    pub local: Local,
    pub picker: ScriptedPicker,
    pub opener: RecordingOpener,
    pub dir: TempDir,
}

pub fn build_rig(check_on_start: bool) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    build_rig_in(dir, check_on_start, false)
}

pub fn build_rig_with_settings(check_on_start: bool) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    build_rig_in(dir, check_on_start, true)
}

pub fn build_rig_with_deps(dir: TempDir, deps: Deps, with_settings: bool) -> Rig {
    let picker = ScriptedPicker::default();
    let opener = RecordingOpener::default();
    let ports = Ports {
        window: Arc::new(TestWindow),
        opener: Arc::new(opener.clone()),
        picker: Arc::new(picker.clone()),
    };
    let config = Config {
        version: "0.1.0-test".to_string(),
        data_dir: dir.path().join("data"),
        cache_dir: dir.path().join("cache"),
    };
    let handle = tokio::runtime::Handle::current();
    let store = Store::new(dir.path().join("state"), handle.clone())
        .with_throttle(Duration::from_millis(10));
    let mut builder = App::builder(config, handle, ports);
    if with_settings {
        sc_settings::register(&mut builder, &store, None).unwrap();
    }
    let local = sc_local::register(&mut builder, &store, deps).unwrap();
    let app = builder.build();
    Rig {
        app,
        local,
        picker,
        opener,
        dir,
    }
}

pub fn build_rig_in(dir: TempDir, check_on_start: bool, with_settings: bool) -> Rig {
    build_rig_with_deps(
        dir,
        Deps {
            check_on_start,
            ..Deps::default()
        },
        with_settings,
    )
}

pub fn slice(app: &App, key: &str) -> Value {
    app.store()
        .get(key)
        .map(|s| (*s.value).clone())
        .unwrap_or(Value::Null)
}

pub fn slice_version(app: &App, key: &str) -> u64 {
    app.store().get(key).map_or(0, |s| s.version)
}

pub async fn wait_slice(app: &App, key: &str, pred: impl Fn(&Value) -> bool) -> Value {
    let mut rx = app.store().bus().subscribe();
    let current = slice(app, key);
    if pred(&current) {
        return current;
    }
    timeout(Duration::from_secs(5), async {
        loop {
            match rx.recv().await {
                Ok(Change::Slice(msg)) if &*msg.key == key => {
                    if pred(&msg.value) {
                        return (*msg.value).clone();
                    }
                }
                Ok(_) => {}
                Err(_) => {
                    let cur = slice(app, key);
                    if pred(&cur) {
                        return cur;
                    }
                }
            }
        }
    })
    .await
    .expect("timed out waiting for slice")
}

pub fn wav_bytes(seconds: f32) -> Vec<u8> {
    let rate: u32 = 22_050;
    let frames = (rate as f32 * seconds).round() as usize;
    let data_bytes = (frames * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..frames {
        let t = i as f32 / rate as f32;
        let sample = ((t * 440.0 * TAU).sin() * 12000.0) as i16;
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

pub fn minimal_png() -> Vec<u8> {
    vec![
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x08, 0xd7, 0x63, 0xf8,
        0xcf, 0xc0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xdd, 0x8d, 0xb0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ]
}

pub fn flac_bytes(
    sample_rate: u32,
    total_samples: u64,
    comments: &[(&str, &str)],
    cover_png: Option<&[u8]>,
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"fLaC");

    let mut streaminfo = [0u8; 34];
    streaminfo[0..2].copy_from_slice(&4096u16.to_be_bytes());
    streaminfo[2..4].copy_from_slice(&4096u16.to_be_bytes());
    let packed: u64 = ((sample_rate as u64 & 0x000f_ffff) << 44)
        | (15u64 << 36)
        | (total_samples & 0x000f_ffff_ffff);
    streaminfo[10..18].copy_from_slice(&packed.to_be_bytes());

    let has_comments = !comments.is_empty();
    let has_cover = cover_png.is_some();

    push_flac_block(&mut out, 0, !has_comments && !has_cover, &streaminfo);

    if has_comments {
        let mut vc = Vec::new();
        let vendor = b"sc-local";
        vc.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
        vc.extend_from_slice(vendor);
        vc.extend_from_slice(&(comments.len() as u32).to_le_bytes());
        for (k, v) in comments {
            let entry = format!("{k}={v}");
            vc.extend_from_slice(&(entry.len() as u32).to_le_bytes());
            vc.extend_from_slice(entry.as_bytes());
        }
        push_flac_block(&mut out, 4, !has_cover, &vc);
    }

    if let Some(png) = cover_png {
        let mut pic = Vec::new();
        pic.extend_from_slice(&3u32.to_be_bytes());
        let mime = b"image/png";
        pic.extend_from_slice(&(mime.len() as u32).to_be_bytes());
        pic.extend_from_slice(mime);
        pic.extend_from_slice(&0u32.to_be_bytes());
        pic.extend_from_slice(&1u32.to_be_bytes());
        pic.extend_from_slice(&1u32.to_be_bytes());
        pic.extend_from_slice(&24u32.to_be_bytes());
        pic.extend_from_slice(&0u32.to_be_bytes());
        pic.extend_from_slice(&(png.len() as u32).to_be_bytes());
        pic.extend_from_slice(png);
        push_flac_block(&mut out, 6, true, &pic);
    }

    let frame_header = [0xffu8, 0xf8, 0x19, 0x08, 0x00];
    let mut frame = Vec::from(frame_header);
    frame.push(crc8(&frame_header));
    frame.extend_from_slice(&[0x00, 0x00, 0x00]);
    let crc = crc16(&frame);
    frame.extend_from_slice(&crc.to_be_bytes());
    out.extend_from_slice(&frame);

    out
}

fn crc8(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &byte in data {
        crc ^= byte;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 {
                (crc << 1) ^ 0x07
            } else {
                crc << 1
            };
        }
    }
    crc
}

fn crc16(data: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &byte in data {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x8005
            } else {
                crc << 1
            };
        }
    }
    crc
}

fn push_flac_block(out: &mut Vec<u8>, kind: u8, last: bool, payload: &[u8]) {
    let header = if last { kind | 0x80 } else { kind };
    out.push(header);
    let len = payload.len() as u32;
    out.push(((len >> 16) & 0xff) as u8);
    out.push(((len >> 8) & 0xff) as u8);
    out.push((len & 0xff) as u8);
    out.extend_from_slice(payload);
}
