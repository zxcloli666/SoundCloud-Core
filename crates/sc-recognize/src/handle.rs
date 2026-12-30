use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sc_api::Api;
use sc_app::{Event, Slice, Stream};
use sc_auth::Auth;
use sc_i18n::Lang;
use sc_player::Player;
use sc_settings::SettingsHandle;
use sc_store::Doc;
use tokio::runtime::Handle as RuntimeHandle;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use crate::file::run_file_session;
use crate::history::{clear_items, remove_item};
use crate::model::{
    RecognizeHistory, RecognizeNotice, RecognizeNoticeKind, RecognizePhase, RecognizeState,
};
use crate::ports::{
    AudioCapturePort, CaptureCaps, CaptureError, CaptureSource, CaptureStream,
    ChannelCaptureStream, PcmChunk,
};
use crate::runner::run_session;
use crate::wire::RecognizeTiming;

const PUSH_CHANNEL_CAP: usize = 64;

#[derive(Default)]
pub(crate) struct ActiveSession {
    pub generation: u64,
    pub task: Option<AbortHandle>,
    pub push_tx: Option<mpsc::Sender<PcmChunk>>,
    pub cancel: Option<Arc<AtomicBool>>,
    pub paused_player: bool,
}

pub(crate) struct Inner {
    pub state: Slice<RecognizeState>,
    pub history: Slice<RecognizeHistory>,
    pub level: Stream,
    pub notice: Event<RecognizeNotice>,
    pub doc: Doc<RecognizeHistory>,
    pub api: Api,
    pub auth: Auth,
    pub player: Player,
    pub settings: SettingsHandle,
    pub capture: Arc<dyn AudioCapturePort>,
    pub timing: RecognizeTiming,
    pub runtime: RuntimeHandle,
    pub active: Mutex<ActiveSession>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        let mut active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(cancel) = active.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some(task) = active.task.take() {
            task.abort();
        }
        active.push_tx = None;
    }
}

#[derive(Clone)]
pub struct Recognize(pub(crate) Arc<Inner>);

impl Recognize {
    pub(crate) fn from_inner(inner: Arc<Inner>) -> Self {
        Self(inner)
    }

    pub fn state(&self) -> RecognizeState {
        self.0.state.get()
    }

    pub fn history(&self) -> RecognizeHistory {
        self.0.history.get()
    }

    pub fn refresh_caps(&self) -> CaptureCaps {
        let caps = self.0.capture.capabilities();
        self.0.state.update(|s| s.caps = caps);
        caps
    }

    pub fn start(&self, source: CaptureSource) {
        let caps = self.0.capture.capabilities();
        let paused_player = self.prepare_start();

        let stream = match self.0.capture.open(source) {
            Ok(stream) => stream,
            Err(err) => {
                let (code, i18n_key) = capture_error_meta(&err);
                let message = self.localize(i18n_key);
                self.0.state.set(RecognizeState {
                    phase: RecognizePhase::Error,
                    source,
                    elapsed_ms: 0,
                    attempt: 0,
                    caps,
                    result: None,
                    error_code: Some(code.to_string()),
                    error_message: Some(message.clone()),
                });
                self.emit_notice(RecognizeNoticeKind::Error, message);
                if paused_player {
                    self.0.player.resume();
                }
                return;
            }
        };

        self.launch_session(source, caps, stream, None, paused_player);
    }

    pub fn start_push(&self, source: CaptureSource) {
        let caps = self.0.capture.capabilities();
        let paused_player = self.prepare_start();
        let (tx, rx) = mpsc::channel(PUSH_CHANNEL_CAP);
        let stream: Box<dyn CaptureStream> = Box::new(ChannelCaptureStream::new(rx));
        self.launch_session(source, caps, stream, Some(tx), paused_player);
    }

    pub fn start_file(&self, path: PathBuf) {
        let caps = self.0.capture.capabilities();
        let paused_player = self.prepare_start();
        self.0.state.set(RecognizeState {
            phase: RecognizePhase::Listening,
            source: CaptureSource::File,
            elapsed_ms: 0,
            attempt: 0,
            caps,
            result: None,
            error_code: None,
            error_message: None,
        });

        let cancel = Arc::new(AtomicBool::new(false));
        let mut active = self.active_guard();
        let generation = active.generation;
        active.cancel = Some(cancel.clone());
        active.paused_player = paused_player;
        let recognize = self.clone();
        let handle = self
            .0
            .runtime
            .spawn(run_file_session(recognize, generation, path, cancel))
            .abort_handle();
        active.task = Some(handle);
    }

    pub fn push_pcm_f32(&self, samples: &[f32], sample_rate: u32, channels: u16) {
        if samples.is_empty() || sample_rate == 0 {
            return;
        }
        let tx = self.active_guard().push_tx.clone();
        if let Some(tx) = tx {
            let _ = tx.try_send(PcmChunk {
                samples: samples.to_vec(),
                sample_rate,
                channels,
            });
        }
    }

    pub fn push_pcm_i16(&self, samples: &[i16], sample_rate: u32, channels: u16) {
        if samples.is_empty() || sample_rate == 0 {
            return;
        }
        let scale = 1.0 / 32_768.0_f32;
        let floats: Vec<f32> = samples.iter().map(|&s| s as f32 * scale).collect();
        self.push_pcm_f32(&floats, sample_rate, channels);
    }

    pub fn stop(&self) {
        let resume_player = {
            let mut active = self.active_guard();
            active.generation = active.generation.wrapping_add(1);
            if let Some(cancel) = active.cancel.take() {
                cancel.store(true, Ordering::Relaxed);
            }
            if let Some(task) = active.task.take() {
                task.abort();
            }
            active.push_tx = None;
            let was_paused = active.paused_player;
            active.paused_player = false;
            was_paused
        };

        let caps = self.0.capture.capabilities();
        self.0.state.update(|s| {
            s.phase = RecognizePhase::Idle;
            s.elapsed_ms = 0;
            s.attempt = 0;
            s.caps = caps;
            s.error_code = None;
            s.error_message = None;
        });

        if resume_player {
            self.0.player.resume();
        }
    }

    pub fn clear_result(&self) {
        let caps = self.0.capture.capabilities();
        let active_phase = self.0.state.get().phase;
        if matches!(
            active_phase,
            RecognizePhase::Listening | RecognizePhase::Matching
        ) {
            return;
        }
        self.0.state.set(RecognizeState::idle(caps));
    }

    pub fn history_remove(&self, id: &str) -> bool {
        let mut history = self.0.doc.get();
        if !remove_item(&mut history, id) {
            return false;
        }
        self.0.doc.set(history.clone());
        self.0.history.set(history);
        true
    }

    pub fn history_clear(&self) {
        let mut history = self.0.doc.get();
        if !clear_items(&mut history) {
            return;
        }
        self.0.doc.set(history.clone());
        self.0.history.set(history);
    }

    pub fn open_settings(&self, source: CaptureSource) -> Result<(), CaptureError> {
        self.0.capture.open_settings(source)
    }

    pub(crate) fn locale(&self) -> String {
        self.0.settings.read(|s| s.language.code().to_string())
    }

    pub(crate) fn localize(&self, key: &str) -> String {
        let lang_code = self.locale();
        sc_i18n::text(Lang::parse(&lang_code), key)
    }

    pub(crate) fn emit_notice(&self, kind: RecognizeNoticeKind, text: String) {
        self.0.notice.emit(&RecognizeNotice { kind, text });
    }

    pub(crate) fn is_current(&self, generation: u64) -> bool {
        self.active_guard().generation == generation
    }

    pub(crate) fn active_guard(&self) -> MutexGuard<'_, ActiveSession> {
        self.0.active.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn prepare_start(&self) -> bool {
        let mut active = self.active_guard();
        active.generation = active.generation.wrapping_add(1);
        if let Some(cancel) = active.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some(task) = active.task.take() {
            task.abort();
        }
        active.push_tx = None;
        let was_already_paused = active.paused_player;
        active.paused_player = false;
        drop(active);

        if was_already_paused {
            true
        } else if self.0.player.now().playing {
            self.0.player.pause();
            true
        } else {
            false
        }
    }

    fn launch_session(
        &self,
        source: CaptureSource,
        caps: CaptureCaps,
        stream: Box<dyn CaptureStream>,
        push_tx: Option<mpsc::Sender<PcmChunk>>,
        paused_player: bool,
    ) {
        tracing::debug!(
            ?source,
            logged_in = self.0.auth.logged_in(),
            "[Recognize] starting capture session"
        );
        self.0.state.set(RecognizeState {
            phase: RecognizePhase::Listening,
            source,
            elapsed_ms: 0,
            attempt: 0,
            caps,
            result: None,
            error_code: None,
            error_message: None,
        });

        let mut active = self.active_guard();
        let generation = active.generation;
        active.push_tx = push_tx;
        active.paused_player = paused_player;
        let recognize = self.clone();
        let handle = self
            .0
            .runtime
            .spawn(run_session(recognize, generation, source, stream))
            .abort_handle();
        active.task = Some(handle);
    }
}

fn capture_error_meta(err: &CaptureError) -> (&'static str, &'static str) {
    match err {
        CaptureError::PermissionDenied => ("permission_denied", "recognize.permission_denied"),
        CaptureError::Unavailable => ("unavailable", "recognize.unavailable"),
        CaptureError::NoDevice => ("no_device", "recognize.no_device"),
        CaptureError::Other(_) => ("capture_failed", "recognize.failed"),
    }
}
