#![allow(dead_code)]

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use sc_mobile_ffi::{MobileLogLevel, MobileLogSink};

pub struct VecLogSink {
    entries: Mutex<Vec<(MobileLogLevel, String, String)>>,
}

impl VecLogSink {
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(Vec::new()),
        }
    }

    pub fn snapshot(&self) -> Vec<(MobileLogLevel, String, String)> {
        self.entries.lock().unwrap().clone()
    }
}

impl MobileLogSink for VecLogSink {
    fn on_log(&self, level: MobileLogLevel, target: String, message: String) {
        self.entries.lock().unwrap().push((level, target, message));
    }
}

#[allow(dead_code)]
pub fn unique_tmp_path(name: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("sc_mobile_ffi_{name}_{nanos}"))
}

#[allow(dead_code)]
pub fn stereo_sine(frames: usize, rate: f32, hz: f32, amp: f32) -> Vec<f32> {
    (0..frames)
        .flat_map(|i| {
            let s = (std::f32::consts::TAU * hz * (i as f32 / rate)).sin() * amp;
            [s, s]
        })
        .collect()
}

#[cfg(feature = "cenc")]
pub fn make_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 8);
    out.extend_from_slice(&((payload.len() + 8) as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    out
}

#[cfg(feature = "cenc")]
pub fn make_fullbox(kind: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(body.len() + 4);
    let f = flags.to_be_bytes();
    payload.push(version);
    payload.extend_from_slice(&f[1..4]);
    payload.extend_from_slice(body);
    make_box(kind, &payload)
}

#[cfg(feature = "cenc")]
pub fn build_cenc_init() -> Vec<u8> {
    let ftyp = make_box(b"ftyp", b"isom\0\0\x02\0isommp41");
    let frma = make_box(b"frma", b"mp4a");
    let mut schm_body = Vec::new();
    schm_body.extend_from_slice(b"cenc");
    schm_body.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    let schm = make_fullbox(b"schm", 0, 0, &schm_body);

    let mut tenc_body = vec![0, 0, 1, 8];
    tenc_body.extend_from_slice(&[0x11u8; 16]);
    let tenc = make_fullbox(b"tenc", 0, 0, &tenc_body);
    let schi = make_box(b"schi", &tenc);
    let sinf = make_box(b"sinf", &[frma, schm, schi].concat());
    let esds = make_fullbox(b"esds", 0, 0, &[0x03, 0x19, 0x00, 0x01, 0x00]);

    let mut enca = vec![0u8; 28];
    enca[7] = 1;
    enca[16..18].copy_from_slice(&2u16.to_be_bytes());
    enca[18..20].copy_from_slice(&16u16.to_be_bytes());
    enca[24..28].copy_from_slice(&(44_100u32 << 16).to_be_bytes());
    enca.extend_from_slice(&esds);
    enca.extend_from_slice(&sinf);

    let stsd = make_fullbox(
        b"stsd",
        0,
        0,
        &[&1u32.to_be_bytes()[..], &make_box(b"enca", &enca)].concat(),
    );
    let trak = make_box(
        b"trak",
        &make_box(b"mdia", &make_box(b"minf", &make_box(b"stbl", &stsd))),
    );
    let mvhd = make_fullbox(b"mvhd", 0, 0, &[0u8; 96]);
    let moov = make_box(b"moov", &[mvhd, trak].concat());
    [ftyp, moov].concat()
}

#[cfg(feature = "cenc")]
pub fn build_cenc_segment(sample: &[u8], iv8: &[u8; 8]) -> Vec<u8> {
    let mfhd = make_fullbox(b"mfhd", 0, 0, &1u32.to_be_bytes());
    let tfhd = make_fullbox(b"tfhd", 0, 0x020000, &1u32.to_be_bytes());

    let mut senc_body = Vec::new();
    senc_body.extend_from_slice(&1u32.to_be_bytes());
    senc_body.extend_from_slice(iv8);
    let senc = make_fullbox(b"senc", 0, 0, &senc_body);

    let trun_len = 12 + 4 + 4 + 4;
    let traf_len = 8 + tfhd.len() + trun_len + senc.len();
    let moof_len = 8 + mfhd.len() + traf_len;
    let data_offset = (moof_len + 8) as i32;

    let mut trun_body = Vec::new();
    trun_body.extend_from_slice(&1u32.to_be_bytes());
    trun_body.extend_from_slice(&data_offset.to_be_bytes());
    trun_body.extend_from_slice(&(sample.len() as u32).to_be_bytes());
    let trun = make_fullbox(b"trun", 0, 0x000201, &trun_body);

    let traf = make_box(b"traf", &[tfhd, trun, senc].concat());
    let moof = make_box(b"moof", &[mfhd, traf].concat());
    let mdat = make_box(b"mdat", sample);
    [moof, mdat].concat()
}

#[cfg(feature = "cenc")]
pub fn extract_mdat(segment: &[u8]) -> Vec<u8> {
    let mut pos = 0usize;
    while pos + 8 <= segment.len() {
        let size = u32::from_be_bytes(segment[pos..pos + 4].try_into().unwrap()) as usize;
        if &segment[pos + 4..pos + 8] == b"mdat" {
            return segment[pos + 8..pos + size].to_vec();
        }
        pos += size;
    }
    panic!("mdat box not found");
}
