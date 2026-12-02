use std::backtrace::Backtrace;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sc_diag::diag::{ErrorEntry, ErrorKind};
use serde::{Deserialize, Serialize};

use crate::errors::{ErrorInput, entry_of};
use crate::fs::write_atomic;
use crate::log_sink::LogSink;
use crate::redact::redact;

pub const PANIC_FILE: &str = "last_panic.json";

#[derive(Serialize, Deserialize)]
struct SavedPanic {
    message: String,
    stack: String,
}

pub fn remember_in(dir: &Path, message: &str, stack: &str) -> Result<(), String> {
    let saved = SavedPanic {
        message: redact(message),
        stack: redact(stack),
    };
    let bytes = serde_json::to_vec(&saved).map_err(|error| error.to_string())?;
    write_atomic(&dir.join(PANIC_FILE), &bytes).map_err(|error| error.to_string())
}

pub fn take(dir: &Path) -> Option<ErrorEntry> {
    let path = dir.join(PANIC_FILE);
    let bytes = std::fs::read(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    let saved: SavedPanic = serde_json::from_slice(&bytes).ok()?;
    Some(entry_of(ErrorInput {
        kind: ErrorKind::Panic,
        message: saved.message,
        stack: Some(saved.stack),
        component_stack: None,
        trace: None,
        context: BTreeMap::new(),
    }))
}

pub fn install_hook(data_dir: PathBuf, sink: LogSink) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let current = std::thread::current();
        let thread = current.name().unwrap_or("unnamed");
        let backtrace = Backtrace::force_capture();
        let stack = backtrace.to_string();
        let message = format!("thread '{thread}' {info}");
        let _ = sink.append("PANIC", &format!("{message}\n{stack}"));
        let _ = remember_in(&data_dir, &message, &stack);
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn a_saved_panic_is_read_once_and_redacted() {
        let dir = TempDir::new().unwrap();
        remember_in(
            dir.path(),
            "thread 'x' panicked at src/a.rs:1:2: Bearer secret_token_1234",
            "frame 0 ?session_id=abc",
        )
        .unwrap();
        assert!(dir.path().join(PANIC_FILE).exists());
        let entry = take(dir.path()).unwrap();
        assert_eq!(entry.kind, ErrorKind::Panic);
        assert_eq!(entry.fingerprint.len(), 16);
        assert!(!entry.message.contains("secret_token_1234"));
        assert!(!entry.stack.as_deref().unwrap_or_default().contains("abc"));
        assert!(!dir.path().join(PANIC_FILE).exists());
        assert!(take(dir.path()).is_none());
    }
}
