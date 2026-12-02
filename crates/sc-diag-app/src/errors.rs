use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, PoisonError};

use sc_diag::diag::{
    ErrorEntry, ErrorKind, MAX_COMPONENT_STACK_CHARS, MAX_CONTEXT_KEYS, MAX_CONTEXT_VALUE_CHARS,
    MAX_ERRORS, MAX_MESSAGE_CHARS, MAX_SHORT_CHARS, MAX_STACK_CHARS,
};
use sc_diag::diag_fingerprint::fingerprint;
use sc_net::trace::valid_trace;

use crate::redact::{cut, redact};

pub const RING_CAPACITY: usize = MAX_ERRORS;

#[derive(Clone, Debug)]
pub struct ErrorInput {
    pub kind: ErrorKind,
    pub message: String,
    pub stack: Option<String>,
    pub component_stack: Option<String>,
    pub trace: Option<String>,
    pub context: BTreeMap<String, String>,
}

pub fn now_iso() -> String {
    chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

pub fn opens_debug(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::Render | ErrorKind::Request | ErrorKind::Playback
    )
}

pub fn is_noise(message: &str) -> bool {
    message.contains("ResizeObserver loop")
}

pub fn entry_of(input: ErrorInput) -> ErrorEntry {
    let clean = |text: &str, max: usize| cut(&redact(text), max);
    let message = clean(&input.message, MAX_MESSAGE_CHARS);
    let stack = input.stack.map(|text| clean(&text, MAX_STACK_CHARS));
    let context: BTreeMap<String, String> = input
        .context
        .into_iter()
        .take(MAX_CONTEXT_KEYS)
        .map(|(key, value)| {
            (
                cut(&key, MAX_SHORT_CHARS),
                clean(&value, MAX_CONTEXT_VALUE_CHARS),
            )
        })
        .collect();
    ErrorEntry {
        at: now_iso(),
        kind: input.kind,
        fingerprint: fingerprint(input.kind, &message, stack.as_deref(), &context),
        message,
        stack,
        component_stack: input
            .component_stack
            .map(|text| clean(&text, MAX_COMPONENT_STACK_CHARS)),
        trace: input.trace.filter(|trace| valid_trace(trace)),
        count: 1,
        context,
    }
}

#[derive(Default)]
pub struct ErrorRing(Mutex<VecDeque<ErrorEntry>>);

impl ErrorRing {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&self, entry: ErrorEntry) -> usize {
        let mut ring = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((index, known)) = ring
            .iter_mut()
            .enumerate()
            .find(|(_, known)| known.fingerprint == entry.fingerprint)
        {
            known.count = known.count.saturating_add(entry.count);
            known.at = entry.at;
            return index;
        }
        if ring.len() >= RING_CAPACITY {
            ring.pop_front();
        }
        ring.push_back(entry);
        ring.len() - 1
    }

    pub fn all(&self) -> Vec<ErrorEntry> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(message: &str) -> ErrorInput {
        ErrorInput {
            kind: ErrorKind::Render,
            message: message.to_string(),
            stack: None,
            component_stack: None,
            trace: Some("ab".repeat(16)),
            context: BTreeMap::new(),
        }
    }

    #[test]
    fn dedupes_refreshes_at_and_caps_at_fifty() {
        let ring = ErrorRing::new();
        let mut first = entry_of(input("same 1"));
        first.at = "2026-01-01T00:00:00.000Z".into();
        ring.record(first.clone());
        let second = entry_of(input("same 2"));
        let second_at = second.at.clone();
        ring.record(second);
        let known = ring.all();
        assert_eq!(known.len(), 1);
        assert_eq!(known[0].count, 2);
        assert_eq!(known[0].at, second_at);
        for number in 0..(RING_CAPACITY + 10) {
            ring.record(entry_of(input(&"m".repeat(number + 1))));
        }
        assert_eq!(ring.all().len(), RING_CAPACITY);
    }

    #[test]
    fn cuts_multibyte_strings_and_validates_trace() {
        let mut long = input(&"ж".repeat(5000));
        long.stack = Some("я".repeat(9000));
        long.component_stack = Some("ф".repeat(5000));
        for number in 0..15 {
            long.context
                .insert(format!("k{number:02}"), "ю".repeat(500));
        }
        let entry = entry_of(long);
        assert_eq!(entry.message.chars().count(), MAX_MESSAGE_CHARS);
        assert_eq!(
            entry.stack.as_deref().unwrap().chars().count(),
            MAX_STACK_CHARS
        );
        assert_eq!(
            entry.component_stack.as_deref().unwrap().chars().count(),
            MAX_COMPONENT_STACK_CHARS
        );
        assert_eq!(entry.context.len(), MAX_CONTEXT_KEYS);
        assert!(
            entry
                .context
                .values()
                .all(|value| value.chars().count() == MAX_CONTEXT_VALUE_CHARS)
        );
        assert_eq!(entry.trace.as_deref(), Some("ab".repeat(16).as_str()));

        let mut bad = input("x");
        bad.trace = Some("AB".repeat(16));
        assert!(entry_of(bad).trace.is_none());
    }

    #[test]
    fn opens_debug_only_for_render_request_and_playback() {
        assert!(opens_debug(ErrorKind::Render));
        assert!(opens_debug(ErrorKind::Request));
        assert!(opens_debug(ErrorKind::Playback));
        assert!(!opens_debug(ErrorKind::Unhandled));
        assert!(!opens_debug(ErrorKind::Rejection));
        assert!(!opens_debug(ErrorKind::Panic));
    }
}
