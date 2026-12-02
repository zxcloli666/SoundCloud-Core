use std::fmt::{self, Write as _};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use chrono::Local;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;

use crate::redact::{redact, sanitize_line};

pub const LOG_FILE_NAME: &str = "desktop.log";
pub const ROTATED_FILE_NAME: &str = "desktop.old.log";
pub const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
pub const MAX_RPC_LOG_CHARS: usize = 4096;

struct Inner {
    dir: PathBuf,
    path: PathBuf,
    rotated: PathBuf,
    max_bytes: u64,
    write_lock: Mutex<()>,
}

#[derive(Clone)]
pub struct LogSink(Arc<Inner>);

impl LogSink {
    pub fn open(dir: &Path) -> Result<Self, String> {
        Self::open_with_cap(dir, MAX_LOG_BYTES)
    }

    pub fn open_with_cap(dir: &Path, max_bytes: u64) -> Result<Self, String> {
        fs::create_dir_all(dir)
            .map_err(|error| format!("failed to create app log dir: {error}"))?;
        let path = dir.join(LOG_FILE_NAME);
        let rotated = dir.join(ROTATED_FILE_NAME);
        rotate_if_large(&path, &rotated, max_bytes);
        Ok(Self(Arc::new(Inner {
            dir: dir.to_path_buf(),
            path,
            rotated,
            max_bytes,
            write_lock: Mutex::new(()),
        })))
    }

    pub fn dir(&self) -> &Path {
        &self.0.dir
    }

    pub fn path(&self) -> &Path {
        &self.0.path
    }

    pub fn rotated_path(&self) -> &Path {
        &self.0.rotated
    }

    pub fn append(&self, level: &str, message: &str) -> Result<(), String> {
        let line = format_line(level, message);
        let add = (line.len() + 1) as u64;
        let _guard = self
            .0
            .write_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let size = fs::metadata(&self.0.path)
            .map(|meta| meta.len())
            .unwrap_or(0);
        if size > self.0.max_bytes || (size > 0 && size.saturating_add(add) > self.0.max_bytes) {
            rotate(&self.0.path, &self.0.rotated);
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.0.path)
            .map_err(|error| format!("failed to open log file: {error}"))?;
        writeln!(file, "{line}").map_err(|error| format!("failed to write log file: {error}"))
    }

    pub fn append_rpc(&self, level: &str, message: &str) -> Result<(), String> {
        let clean = sanitize_line(message, MAX_RPC_LOG_CHARS);
        self.append(level, &clean)
    }

    pub fn write_session_banner(&self, version: &str) {
        let _ = self.append("INFO", "------------ SESSION STARTED -----------------");
        let _ = self.append(
            "INFO",
            &format!(
                "SoundCloud Desktop {version} on {} {}",
                std::env::consts::OS,
                std::env::consts::ARCH
            ),
        );
        let _ = self.append("INFO", &format!("Log file: {}", self.path().display()));
    }
}

pub fn format_line(level: &str, message: &str) -> String {
    let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S");
    format!("[{timestamp}] [{level}] {}", redact(message))
}

fn rotate_if_large(path: &Path, rotated: &Path, max_bytes: u64) {
    let too_large = fs::metadata(path)
        .map(|meta| meta.len() > max_bytes)
        .unwrap_or(false);
    if too_large {
        rotate(path, rotated);
    }
}

fn rotate(path: &Path, rotated: &Path) {
    let _ = fs::remove_file(rotated);
    let _ = fs::rename(path, rotated);
}

#[derive(Clone)]
pub struct FileLogLayer {
    sink: LogSink,
}

impl FileLogLayer {
    pub fn new(sink: LogSink) -> Self {
        Self { sink }
    }
}

impl<S: Subscriber> Layer<S> for FileLogLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let level = match *event.metadata().level() {
            Level::ERROR => "ERROR",
            Level::WARN => "WARN",
            Level::INFO => "INFO",
            Level::DEBUG => "DEBUG",
            Level::TRACE => "TRACE",
        };
        let mut visitor = EventVisitor::default();
        event.record(&mut visitor);
        let text = visitor.finish();
        if !text.is_empty() {
            let _ = self
                .sink
                .append(level, &sanitize_line(&text, MAX_RPC_LOG_CHARS));
        }
    }
}

#[derive(Default)]
struct EventVisitor {
    message: Option<String>,
    fields: String,
}

impl EventVisitor {
    fn push_field(&mut self, name: &str, value: fmt::Arguments<'_>) {
        if !self.fields.is_empty() {
            self.fields.push(' ');
        }
        let _ = write!(self.fields, "{name}={value}");
    }

    fn finish(self) -> String {
        match (self.message, self.fields.is_empty()) {
            (Some(msg), true) => msg,
            (Some(msg), false) => format!("{msg} {}", self.fields),
            (None, _) => self.fields,
        }
    }
}

impl Visit for EventVisitor {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = Some(value.to_string());
        } else {
            self.push_field(field.name(), format_args!("{value}"));
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            self.message = Some(format!("{value:?}"));
        } else {
            self.push_field(field.name(), format_args!("{value:?}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;
    use tracing_subscriber::layer::SubscriberExt;

    use super::*;

    #[test]
    fn rotates_on_startup_only_when_larger_than_cap() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(LOG_FILE_NAME);
        let rotated = dir.path().join(ROTATED_FILE_NAME);

        fs::write(&path, b"small").unwrap();
        let _ = LogSink::open(dir.path()).unwrap();
        assert!(path.exists());
        assert!(!rotated.exists());

        fs::write(&path, vec![b'x'; (MAX_LOG_BYTES + 1) as usize]).unwrap();
        let _ = LogSink::open(dir.path()).unwrap();
        assert!(!path.exists());
        assert!(rotated.exists());
    }

    #[test]
    fn rotates_at_runtime_when_writes_exceed_cap() {
        let dir = TempDir::new().unwrap();
        let sink = LogSink::open_with_cap(dir.path(), 200).unwrap();
        for index in 0..8 {
            sink.append("INFO", &format!("runtime entry {index} {}", "a".repeat(30)))
                .unwrap();
        }
        assert!(sink.path().exists());
        assert!(sink.rotated_path().exists());
        let current = fs::read_to_string(sink.path()).unwrap();
        assert!(current.contains("runtime entry 7"));
        assert!(fs::metadata(sink.path()).unwrap().len() <= 200);

        let full_dir = TempDir::new().unwrap();
        let full_sink = LogSink::open(full_dir.path()).unwrap();
        fs::write(full_sink.path(), vec![b'x'; MAX_LOG_BYTES as usize]).unwrap();
        full_sink.append("INFO", "crosses five mib").unwrap();
        assert!(full_sink.rotated_path().exists());
        assert_eq!(
            fs::metadata(full_sink.rotated_path()).unwrap().len(),
            MAX_LOG_BYTES
        );
        assert!(
            fs::read_to_string(full_sink.path())
                .unwrap()
                .contains("crosses five mib")
        );
    }

    #[test]
    fn tracing_layer_writes_formatted_redacted_lines() {
        let dir = TempDir::new().unwrap();
        let sink = LogSink::open(dir.path()).unwrap();
        let subscriber = tracing_subscriber::registry().with(FileLogLayer::new(sink.clone()));
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!(
                token = "Bearer secret_tok_999",
                "[Api] failed ?session_id=hide_me"
            );
            tracing::error!("Cookie: scd_session=secret_cookie");
        });
        let content = fs::read_to_string(sink.path()).unwrap();
        assert!(content.contains("[WARN]"));
        assert!(content.contains("[ERROR]"));
        assert!(content.contains("session_id=***"));
        assert!(content.contains("Bearer ***"));
        assert!(!content.contains("secret_tok_999"));
        assert!(!content.contains("hide_me"));
        assert!(!content.contains("secret_cookie"));
    }
}
