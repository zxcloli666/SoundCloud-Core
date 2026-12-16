use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sc_audio::OutputTick;
use sc_model::Track;
use sc_player::PlayerClock;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::AbortHandle;

pub fn unix_ms_f64() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

pub fn sample_clocks() -> (Instant, f64) {
    let mut best = (Duration::MAX, Instant::now(), unix_ms_f64());
    for _ in 0..16 {
        let before = Instant::now();
        let unix = unix_ms_f64();
        let after = Instant::now();
        let span = after.saturating_duration_since(before);
        if span < best.0 {
            best = (span, before + span / 2, unix);
            if span < Duration::from_micros(250) {
                break;
            }
        }
    }
    (best.1, best.2)
}

pub fn make_wav(secs: f64, sr: u32, stereo: bool, lead_silence: f64) -> Vec<u8> {
    let ch: u16 = if stereo { 2 } else { 1 };
    let bps: u16 = if stereo { 16 } else { 8 };
    let align = ch * (bps / 8);
    let frames = (secs * f64::from(sr)).round() as usize;
    let lead_frames = (lead_silence * f64::from(sr)).round() as usize;
    let data = (frames * usize::from(align)) as u32;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&ch.to_le_bytes());
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&(sr * u32::from(align)).to_le_bytes());
    out.extend_from_slice(&align.to_le_bytes());
    out.extend_from_slice(&bps.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for i in 0..frames {
        let s = if i < lead_frames {
            0.0
        } else {
            let t = i as f64 / f64::from(sr);
            (t * std::f64::consts::TAU * 220.0).sin() * 0.3
        };
        if stereo {
            let v = (s * 32767.0) as i16;
            out.extend_from_slice(&v.to_le_bytes());
            out.extend_from_slice(&v.to_le_bytes());
        } else {
            out.push((128.0 + s * 100.0).clamp(8.0, 248.0) as u8);
        }
    }
    out
}

pub async fn start_wav_server(wavs: Vec<(i64, Vec<u8>)>) -> (String, AbortHandle) {
    let wavs = Arc::new(wavs);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let wavs = wavs.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                let path = path.split('?').next().unwrap_or(path);
                let (status, ctype, extra, body): (&str, &str, &str, Vec<u8>) = match path {
                    "/me" => (
                        "200 OK",
                        "application/json",
                        "",
                        br#"{"id":1,"urn":"soundcloud:users:1","username":"tester"}"#.to_vec(),
                    ),
                    p if p.starts_with("/tracks/") && p.ends_with("/stream") => {
                        let id = p.trim_start_matches("/tracks/").trim_end_matches("/stream");
                        let resp = format!(
                            "HTTP/1.1 307 Temporary Redirect\r\nLocation: /audio/{id}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                        return;
                    }
                    p if p.starts_with("/audio/") => {
                        let id = p
                            .trim_start_matches("/audio/")
                            .rsplit([':', 'A'])
                            .next()
                            .and_then(|s| s.parse::<i64>().ok())
                            .unwrap_or(1);
                        let data = wavs
                            .iter()
                            .find(|(tid, _)| *tid == id)
                            .map(|(_, b)| b.clone())
                            .unwrap_or_else(|| wavs[0].1.clone());
                        ("200 OK", "audio/wav", "x-audio-quality: hq\r\n", data)
                    }
                    _ => ("200 OK", "application/json", "", b"{}".to_vec()),
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = sock.write_all(head.as_bytes()).await;
                let _ = sock.write_all(&body).await;
            });
        }
    });
    (format!("http://{addr}"), task.abort_handle())
}

pub fn make_track(id: i64, secs: f64) -> Track {
    serde_json::from_value(json!({
        "id": id,
        "urn": format!("soundcloud:tracks:{id}"),
        "title": format!("track {id}"),
        "duration": (secs * 1000.0) as u64,
        "user": { "id": 1, "urn": "soundcloud:users:1", "username": "artist" },
    }))
    .unwrap()
}

pub fn parse_clock(v: &Value) -> Option<PlayerClock> {
    Some(PlayerClock {
        pos: v.get("pos")?.as_f64()?,
        at: v.get("at")?.as_u64()?,
        rate: v.get("rate")?.as_f64()?,
        playing: v.get("playing")?.as_bool()?,
    })
}

pub fn extrapolate(clock: &PlayerClock, duration: f64, now_ms: f64) -> f64 {
    let rate = if clock.rate == 0.0 { 1.0 } else { clock.rate };
    let elapsed = if clock.playing {
        ((now_ms - clock.at as f64).max(0.0) / 1000.0) * rate
    } else {
        0.0
    };
    let raw = (clock.pos + elapsed).max(0.0);
    if duration > 0.0 {
        raw.min(duration)
    } else {
        raw
    }
}

pub fn audible_at(ticks: &[OutputTick], t: Instant) -> Option<f64> {
    if ticks.is_empty() {
        return None;
    }
    let seg_start = |tk: &OutputTick| tk.at + Duration::from_secs_f64(tk.latency_secs.max(0.0));
    let seg_end = |tk: &OutputTick| {
        seg_start(tk) + Duration::from_secs_f64(tk.frames as f64 / f64::from(tk.sample_rate))
    };
    let idx = ticks.partition_point(|tk| seg_start(tk) <= t);
    if idx == 0 {
        return Some(ticks[0].source_before);
    }
    let cur = &ticks[idx - 1];
    let s0 = seg_start(cur);
    let s1 = seg_end(cur);
    if t <= s1 {
        let span = (s1 - s0).as_secs_f64();
        let frac = if span > 0.0 {
            (t - s0).as_secs_f64() / span
        } else {
            0.0
        };
        return Some(cur.source_before + (cur.source_after - cur.source_before) * frac);
    }
    Some(cur.source_after)
}
