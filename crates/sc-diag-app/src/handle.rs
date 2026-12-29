use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use sc_api::Api;
use sc_app::{Bus, Slice};
use sc_audio_diag::{AudioSnapshot, AudioStats, AudioTraceRing, TraceEntry};
use sc_auth::Auth;
use sc_cache::Cache;
use sc_diag::diag::{App as WireApp, ErrorEntry, MAX_SHORT_CHARS, Session, TriggerKind};
use sc_net::{Attempt, Net};
use sc_netcheck::NetCheck;
use sc_settings::SettingsHandle;
use tokio::runtime::Handle;
use tokio::sync::{Mutex as AsyncMutex, Notify};
use tokio::task::AbortHandle;

use crate::audio::AudioSlot;
use crate::config::{AppMeta, DiagConfig, DiagDeps};
use crate::errors::{ErrorInput, ErrorRing, entry_of, opens_debug};
use crate::flush;
use crate::install;
use crate::listen;
use crate::log_sink::LogSink;
use crate::panic;
use crate::queue::{Delivery, FLUSH_AT, Queue};
use crate::redact::cut;
use crate::rpc::{DiagInfo, DiagLogLevel, DiagReportResult};
use crate::session;

pub(crate) struct Inner {
    pub(crate) started: Instant,
    pub(crate) app: AppMeta,
    pub(crate) install_id: String,
    pub(crate) downloads_dir: Option<PathBuf>,
    pub(crate) upload_timeout: Duration,
    pub(crate) log_sink: LogSink,
    pub(crate) net: Net,
    pub(crate) api: Api,
    pub(crate) auth: Auth,
    pub(crate) settings: SettingsHandle,
    pub(crate) netcheck: Option<NetCheck>,
    pub(crate) slice: Option<Slice<DiagInfo>>,
    pub(crate) audio: AudioSlot,
    pub(crate) errors: ErrorRing,
    pub(crate) queue: Mutex<Queue>,
    pub(crate) last_saved_file: Mutex<Option<PathBuf>>,
    pub(crate) flush_notify: Arc<Notify>,
    pub(crate) flushing: AsyncMutex<()>,
    pub(crate) tasks: Mutex<Vec<AbortHandle>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        let tasks: Vec<_> = self
            .tasks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain(..)
            .collect();
        for task in tasks {
            task.abort();
        }
    }
}

#[derive(Clone)]
pub struct DiagHandle(pub(crate) Arc<Inner>);

impl DiagHandle {
    pub(crate) fn start(
        config: DiagConfig,
        deps: DiagDeps,
        runtime: &Handle,
        bus: &Bus,
        slice: Option<Slice<DiagInfo>>,
    ) -> Result<Self, String> {
        let log_sink = match config.log_sink {
            Some(sink) => sink,
            None => LogSink::open(&config.log_dir)?,
        };
        let reporting = deps.settings.get().send_error_reports;
        let install_id = install::load_or_create(&config.data_dir);
        let errors = ErrorRing::new();
        let mut queue = Queue::load(&config.data_dir, reporting);
        if let Some(entry) = panic::take(&config.data_dir) {
            errors.record(entry.clone());
            if reporting {
                queue.push(entry);
            }
        }
        let handle = Self(Arc::new(Inner {
            started: Instant::now(),
            app: config.app,
            install_id,
            downloads_dir: config.downloads_dir,
            upload_timeout: config.upload_timeout,
            log_sink,
            net: deps.net,
            api: deps.api,
            auth: deps.auth,
            settings: deps.settings,
            netcheck: deps.netcheck,
            slice,
            audio: AudioSlot::new(),
            errors,
            queue: Mutex::new(queue),
            last_saved_file: Mutex::new(None),
            flush_notify: Arc::new(Notify::new()),
            flushing: AsyncMutex::new(()),
            tasks: Mutex::new(Vec::new()),
        }));
        handle.publish_info();
        handle.spawn_tasks(runtime, bus, deps.cache, config.flush_interval);
        Ok(handle)
    }

    fn spawn_tasks(
        &self,
        runtime: &Handle,
        bus: &Bus,
        cache: Option<Cache>,
        flush_interval: Duration,
    ) {
        let mut tasks = self.0.tasks.lock().unwrap_or_else(PoisonError::into_inner);
        let api_rx = self.0.api.subscribe();
        tasks.push(
            runtime
                .spawn(listen::api_loop(Arc::downgrade(&self.0), api_rx))
                .abort_handle(),
        );
        if let Some(cache) = cache {
            let cache_rx = cache.subscribe();
            tasks.push(
                runtime
                    .spawn(listen::cache_loop(Arc::downgrade(&self.0), cache_rx))
                    .abort_handle(),
            );
        }
        let bus_rx = bus.subscribe();
        tasks.push(
            runtime
                .spawn(listen::bus_loop(Arc::downgrade(&self.0), bus_rx))
                .abort_handle(),
        );
        tasks.push(
            runtime
                .spawn(flush::flush_loop(
                    Arc::downgrade(&self.0),
                    flush_interval,
                    self.0.flush_notify.clone(),
                ))
                .abort_handle(),
        );
    }

    pub fn shutdown(&self) {
        let tasks: Vec<_> = self
            .0
            .tasks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain(..)
            .collect();
        for task in tasks {
            task.abort();
        }
    }

    pub fn log_sink(&self) -> &LogSink {
        &self.0.log_sink
    }

    pub fn install_id(&self) -> &str {
        &self.0.install_id
    }

    pub fn last_saved_file(&self) -> Option<PathBuf> {
        self.0
            .last_saved_file
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn info(&self) -> DiagInfo {
        DiagInfo {
            log_dir: self.0.log_sink.dir().to_string_lossy().into_owned(),
            log_file: self.0.log_sink.path().to_string_lossy().into_owned(),
            last_saved_file: self
                .last_saved_file()
                .map(|path| path.to_string_lossy().into_owned()),
        }
    }

    pub fn log_rpc(&self, level: DiagLogLevel, message: &str) -> Result<(), String> {
        self.0.log_sink.append_rpc(level.as_str(), message)
    }

    pub fn report_error(&self, input: ErrorInput) -> usize {
        if opens_debug(input.kind) {
            self.0.net.trace_state().open_debug();
        }
        let entry = entry_of(input);
        self.0.errors.record(entry.clone());
        let queued = self
            .0
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(entry);
        if queued >= FLUSH_AT {
            self.0.flush_notify.notify_one();
        }
        queued
    }

    pub async fn send_report(&self, trigger: TriggerKind) -> Result<DiagReportResult, String> {
        flush::send_report(self, trigger).await
    }

    pub async fn flush_now(&self) -> Option<Delivery> {
        flush::flush_once(self).await
    }

    pub fn errors_snapshot(&self) -> Vec<ErrorEntry> {
        self.0.errors.all()
    }

    pub fn attach_audio(&self, stats: Arc<AudioStats>, trace: Arc<AudioTraceRing>) {
        self.0.audio.attach(stats, trace);
    }

    pub fn audio_snapshot(&self) -> Option<AudioSnapshot> {
        self.0.audio.snapshot()
    }

    pub fn audio_trace(&self) -> Vec<TraceEntry> {
        self.0.audio.trace()
    }

    pub(crate) fn audio_log_lines(&self) -> Vec<String> {
        self.0.audio.log_lines()
    }

    pub fn queue_len(&self) -> usize {
        self.0
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    pub(crate) fn sync_reporting(&self) {
        let enabled = self.0.settings.get().send_error_reports;
        self.0
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .set_enabled(enabled);
    }

    pub(crate) fn app_snapshot(&self) -> WireApp {
        WireApp {
            version: cut(&self.0.app.version, MAX_SHORT_CHARS),
            os: cut(&self.0.app.os, MAX_SHORT_CHARS),
            os_version: cut(&self.0.app.os_version, MAX_SHORT_CHARS),
            arch: cut(&self.0.app.arch, MAX_SHORT_CHARS),
            install: cut(&self.0.app.install, MAX_SHORT_CHARS),
            locale: cut(self.0.settings.get().language.code(), MAX_SHORT_CHARS),
            id: self.0.install_id.clone(),
        }
    }

    pub(crate) fn session_snapshot(&self, attempts: &[Attempt]) -> Session {
        session::snapshot(self.0.started, &self.0.auth, &self.0.settings, attempts)
    }

    pub(crate) fn remember_saved_file(&self, path: PathBuf) {
        *self
            .0
            .last_saved_file
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(path);
        self.publish_info();
    }

    fn publish_info(&self) {
        if let Some(slice) = &self.0.slice {
            slice.set(self.info());
        }
    }
}
