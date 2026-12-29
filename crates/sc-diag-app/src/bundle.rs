use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use chrono::{TimeZone, Utc};
use sc_diag::diag::{
    App, Attempt as WireAttempt, BUNDLE_KIND, BUNDLE_VERSION, Bundle, ErrorEntry, ErrorKind,
    MAX_BUNDLE_BYTES, MAX_ERROR_CHARS, MAX_LOG_LINE_CHARS, MAX_LOG_LINES, MAX_NETCHECK_CHARS,
    MAX_PATH_CHARS, Session, Trigger, TriggerKind,
};
use sc_net::Attempt;

use crate::errors::now_iso;
use crate::redact::{cut, redact};

pub const LOG_READ_BYTES: u64 = 1024 * 1024;
const DROP_STEP: usize = 10;

pub struct Inputs {
    pub app: App,
    pub session: Session,
    pub trigger: TriggerKind,
    pub netcheck: Option<String>,
    pub log_path: Option<PathBuf>,
}

fn iso(at_ms: u64) -> String {
    Utc.timestamp_millis_opt(at_ms as i64)
        .single()
        .map_or_else(now_iso, |at| {
            at.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
        })
}

fn attempt_wire(attempt: Attempt) -> WireAttempt {
    WireAttempt {
        at: iso(attempt.at_ms),
        trace: attempt.trace,
        span: attempt.span,
        debug: attempt.debug,
        service: attempt.service,
        method: attempt.method,
        path: cut(&redact(&attempt.path), MAX_PATH_CHARS),
        hop: attempt.hop,
        status: attempt.status,
        ms: attempt.ms.into(),
        error: attempt
            .error
            .map(|error| cut(&redact(&error), MAX_ERROR_CHARS)),
        bytes: attempt.bytes,
    }
}

pub fn log_tail(path: &Path) -> Vec<String> {
    let Ok(mut file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let size = file.metadata().map_or(0, |meta| meta.len());
    let offset = size.saturating_sub(LOG_READ_BYTES);
    let _ = file.seek(SeekFrom::Start(offset));
    let mut bytes = Vec::new();
    let _ = file.read_to_end(&mut bytes);
    let slice = if offset > 0 {
        match bytes.iter().position(|&byte| byte == b'\n') {
            Some(pos) => &bytes[pos + 1..],
            None => &[][..],
        }
    } else {
        &bytes[..]
    };
    let text = String::from_utf8_lossy(slice);
    let matched: Vec<&str> = text
        .lines()
        .filter(|line| {
            line.contains("[WARN]")
                || line.contains("[ERROR]")
                || line.contains("[PANIC]")
                || line.contains("SESSION STARTED")
                || line.contains("SoundCloud Desktop ")
        })
        .collect();
    let start = matched.len().saturating_sub(MAX_LOG_LINES);
    matched[start..]
        .iter()
        .map(|line| cut(&redact(line), MAX_LOG_LINE_CHARS))
        .collect()
}

pub fn build(inputs: Inputs, attempts: Vec<Attempt>, errors: Vec<ErrorEntry>) -> Vec<u8> {
    build_with_audio(inputs, attempts, errors, Vec::new())
}

pub fn build_with_audio(
    inputs: Inputs,
    attempts: Vec<Attempt>,
    errors: Vec<ErrorEntry>,
    audio_lines: Vec<String>,
) -> Vec<u8> {
    let error = (inputs.trigger == TriggerKind::Render)
        .then(|| {
            errors
                .iter()
                .rposition(|entry| entry.kind == ErrorKind::Render)
        })
        .flatten()
        .map(|index| index as u32);
    let mut tail = inputs.log_path.as_deref().map(log_tail).unwrap_or_default();
    if !audio_lines.is_empty() {
        let extra: Vec<String> = audio_lines
            .into_iter()
            .take(MAX_LOG_LINES)
            .map(|line| cut(&redact(&line), MAX_LOG_LINE_CHARS))
            .collect();
        let keep = MAX_LOG_LINES.saturating_sub(extra.len());
        if tail.len() > keep {
            tail.drain(..tail.len() - keep);
        }
        tail.extend(extra);
    }
    let mut bundle = Bundle {
        kind: BUNDLE_KIND.to_string(),
        v: BUNDLE_VERSION,
        at: now_iso(),
        app: inputs.app,
        session: inputs.session,
        trigger: Trigger {
            kind: inputs.trigger,
            error,
        },
        attempts: attempts.into_iter().map(attempt_wire).collect(),
        errors,
        netcheck: inputs
            .netcheck
            .map(|text| cut(&redact(&text), MAX_NETCHECK_CHARS)),
        log_tail: tail,
    };
    trim_to_cap(&mut bundle)
}

fn trim_to_cap(bundle: &mut Bundle) -> Vec<u8> {
    loop {
        let bytes = serde_json::to_vec(bundle).unwrap_or_default();
        if bytes.len() <= MAX_BUNDLE_BYTES {
            return bytes;
        }
        if !bundle.attempts.is_empty() {
            let step = DROP_STEP.min(bundle.attempts.len());
            bundle.attempts.drain(..step);
        } else if !bundle.log_tail.is_empty() {
            let step = DROP_STEP.min(bundle.log_tail.len());
            bundle.log_tail.drain(..step);
        } else if bundle.netcheck.is_some() {
            bundle.netcheck = None;
        } else if drop_oldest_non_trigger_error(bundle) || trim_error_stacks(bundle) {
            continue;
        } else {
            return bytes;
        }
    }
}

fn drop_oldest_non_trigger_error(bundle: &mut Bundle) -> bool {
    let trigger_index = bundle.trigger.error.map(|index| index as usize);
    let remove = (0..bundle.errors.len()).find(|&index| Some(index) != trigger_index);
    let Some(index) = remove else {
        return false;
    };
    bundle.errors.remove(index);
    if let Some(current) = bundle.trigger.error
        && index < current as usize
    {
        bundle.trigger.error = Some(current - 1);
    }
    true
}

fn trim_error_stacks(bundle: &mut Bundle) -> bool {
    for entry in &mut bundle.errors {
        if entry.component_stack.take().is_some() {
            return true;
        }
    }
    for entry in &mut bundle.errors {
        if entry.stack.take().is_some() {
            return true;
        }
    }
    false
}
