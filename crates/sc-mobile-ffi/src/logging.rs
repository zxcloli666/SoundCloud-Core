use std::fmt::{self, Write};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Once, RwLock};

use tracing::field::{Field, Visit};
use tracing::{Event, Level, Metadata, Subscriber, span};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MobileLogLevel {
    Off,
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl MobileLogLevel {
    fn to_rank(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Error => 1,
            Self::Warn => 2,
            Self::Info => 3,
            Self::Debug => 4,
            Self::Trace => 5,
        }
    }

    fn from_tracing(level: Level) -> Self {
        match level {
            Level::ERROR => Self::Error,
            Level::WARN => Self::Warn,
            Level::INFO => Self::Info,
            Level::DEBUG => Self::Debug,
            Level::TRACE => Self::Trace,
        }
    }
}

#[uniffi::export(with_foreign)]
pub trait MobileLogSink: Send + Sync {
    fn on_log(&self, level: MobileLogLevel, target: String, message: String);
}

static LOG_LEVEL: AtomicU8 = AtomicU8::new(3);
static LOG_SINK: RwLock<Option<Arc<dyn MobileLogSink>>> = RwLock::new(None);
static INSTALL_ONCE: Once = Once::new();

#[uniffi::export]
pub fn init_mobile_logging(level: MobileLogLevel, sink: Arc<dyn MobileLogSink>) {
    LOG_LEVEL.store(level.to_rank(), Ordering::Relaxed);
    if let Ok(mut guard) = LOG_SINK.write() {
        *guard = Some(sink);
    }
    INSTALL_ONCE.call_once(|| {
        let _ = tracing::subscriber::set_global_default(MobileSubscriber);
        install_panic_hook();
    });
    tracing::callsite::rebuild_interest_cache();
}

#[uniffi::export]
pub fn set_mobile_log_level(level: MobileLogLevel) {
    LOG_LEVEL.store(level.to_rank(), Ordering::Relaxed);
    tracing::callsite::rebuild_interest_cache();
}

fn emit_to_sink(level: MobileLogLevel, target: &str, message: String) {
    let sink = LOG_SINK.read().ok().and_then(|guard| guard.clone());
    if let Some(sink) = sink {
        sink.on_log(level, target.to_owned(), message);
    }
}

fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("unknown panic payload");
        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "unknown location".to_owned());
        let msg = format!("panic at {location}: {payload}");
        emit_to_sink(MobileLogLevel::Error, "sc_mobile_ffi::panic", msg);
        prev(info);
    }));
}

struct MobileSubscriber;

impl Subscriber for MobileSubscriber {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        let level = MobileLogLevel::from_tracing(*metadata.level()).to_rank();
        let active = LOG_LEVEL.load(Ordering::Relaxed);
        active > 0 && level <= active
    }

    fn new_span(&self, _span: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }

    fn record(&self, _span: &span::Id, _values: &span::Record<'_>) {}

    fn record_follows_from(&self, _span: &span::Id, _follows: &span::Id) {}

    fn event(&self, event: &Event<'_>) {
        let meta = event.metadata();
        if !self.enabled(meta) {
            return;
        }
        let mut visitor = MessageVisitor::default();
        event.record(&mut visitor);
        let level = MobileLogLevel::from_tracing(*meta.level());
        emit_to_sink(level, meta.target(), visitor.finish());
    }

    fn enter(&self, _span: &span::Id) {}

    fn exit(&self, _span: &span::Id) {}
}

#[derive(Default)]
struct MessageVisitor {
    message: Option<String>,
    fields: String,
}

impl MessageVisitor {
    fn push_field(&mut self, name: &str, value: fmt::Arguments<'_>) {
        if name == "message" {
            self.message = Some(fmt::format(value));
            return;
        }
        if !self.fields.is_empty() {
            self.fields.push(' ');
        }
        let _ = write!(self.fields, "{name}={value}");
    }

    fn finish(self) -> String {
        match (self.message, self.fields.is_empty()) {
            (Some(msg), true) => msg,
            (Some(msg), false) => format!("{msg} {}", self.fields),
            (None, false) => self.fields,
            (None, true) => String::new(),
        }
    }
}

impl Visit for MessageVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.push_field(field.name(), format_args!("{value:?}"));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.push_field(field.name(), format_args!("{value}"));
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.push_field(field.name(), format_args!("{value}"));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.push_field(field.name(), format_args!("{value}"));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.push_field(field.name(), format_args!("{value}"));
    }
}
