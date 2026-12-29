use std::sync::{Arc, Mutex, PoisonError};

use sc_audio_diag::{AudioSnapshot, AudioStats, AudioTraceRing, TraceEntry};
use sc_diag::diag::MAX_LOG_LINE_CHARS;
use serde::Serialize;

use crate::redact::{cut, redact};

const MAX_TRACE_EVENTS: usize = 24;
const MAX_TRACE_LINES: usize = 4;
const TRACE_PREFIX: &str = "[AUDIO_TRACE]";

#[derive(Default)]
struct AudioSources {
    stats: Option<Arc<AudioStats>>,
    trace: Option<Arc<AudioTraceRing>>,
}

#[derive(Default)]
pub(crate) struct AudioSlot(Mutex<AudioSources>);

impl AudioSlot {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn attach(&self, stats: Arc<AudioStats>, trace: Arc<AudioTraceRing>) {
        let mut guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        guard.stats = Some(stats);
        guard.trace = Some(trace);
    }

    pub(crate) fn snapshot(&self) -> Option<AudioSnapshot> {
        let stats = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .stats
            .clone()?;
        Some(stats.snapshot())
    }

    pub(crate) fn trace(&self) -> Vec<TraceEntry> {
        let trace = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .trace
            .clone();
        trace.map_or_else(Vec::new, |ring| ring.dump())
    }

    pub(crate) fn log_lines(&self) -> Vec<String> {
        let (stats, trace) = {
            let guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            (guard.stats.clone(), guard.trace.clone())
        };
        let snapshot = stats.map(|s| s.snapshot());
        let events = trace.map_or_else(Vec::new, |ring| ring.dump());
        format_lines(snapshot.as_ref(), &events)
    }
}

pub fn format_lines(snapshot: Option<&AudioSnapshot>, trace: &[TraceEntry]) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(snap) = snapshot {
        lines.push(sanitize(format_snapshot(snap)));
    }
    if !trace.is_empty() {
        let start = trace.len().saturating_sub(MAX_TRACE_EVENTS);
        lines.extend(format_trace(&trace[start..]));
    }
    lines
}

fn format_snapshot(snap: &AudioSnapshot) -> String {
    let codec = wire_name(&snap.codec);
    let stages = if snap.active_stages.is_empty() {
        "none".to_string()
    } else {
        snap.active_stages.join(",")
    };
    format!(
        "[AUDIO] codec={codec} src={}x{} out={}x{} bypassed={} stages={stages} cb={} frames={} xruns={} cb_us={}/{}/{} peak={:.1}/{:.1}dB gr={:.1}dB clips={} drift={:.1}ms load={}ms ttfa={}ms seek={}ms({}) err={} rebuf={} cenc={}/{}",
        snap.src_sample_rate,
        snap.src_channels,
        snap.out_sample_rate,
        snap.out_channels,
        snap.bypassed,
        snap.callbacks_total,
        snap.frames_processed,
        snap.xruns_total,
        snap.cb_us_last,
        snap.cb_us_max,
        snap.cb_budget_us,
        snap.peak_l_db,
        snap.peak_r_db,
        snap.limiter_gr_db,
        snap.clip_samples,
        snap.clock_drift_ms,
        snap.load_ms,
        snap.ttfa_ms,
        snap.last_seek_ms,
        snap.seeks_total,
        snap.decode_errors,
        snap.rebuffer_count,
        snap.cenc_segments_ok,
        snap.cenc_segments_err,
    )
}

fn format_trace(entries: &[TraceEntry]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::from(TRACE_PREFIX);
    for entry in entries {
        let kind = wire_name(&entry.kind);
        let item = format!(
            " #{}@{}ms:{kind}({},{})",
            entry.seq, entry.at_ms, entry.a, entry.b
        );
        if current.len() > TRACE_PREFIX.len()
            && current.chars().count() + item.chars().count() > MAX_LOG_LINE_CHARS
        {
            lines.push(sanitize(std::mem::replace(
                &mut current,
                String::from(TRACE_PREFIX),
            )));
            if lines.len() >= MAX_TRACE_LINES {
                return lines;
            }
        }
        current.push_str(&item);
    }
    if current.len() > TRACE_PREFIX.len() && lines.len() < MAX_TRACE_LINES {
        lines.push(sanitize(current));
    }
    lines
}

fn wire_name<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value)
        .map(|s| s.trim_matches('"').to_string())
        .unwrap_or_else(|_| "unknown".to_string())
}

fn sanitize(line: String) -> String {
    cut(&redact(&line), MAX_LOG_LINE_CHARS)
}
