mod outcome;
mod runner;

use std::sync::{Arc, Mutex, PoisonError};

use tokio::runtime::{Builder, Runtime};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use crate::platform::{RecognizeListener, RecognizeTransport};
use crate::types::{
    RecognizeClientConfig, RecognizeClientEvent, RecognizeClientPhase, RecognizeClientState,
    RecognizeFfiError,
};

const DEFAULT_SCHEDULE: [u32; 3] = [3_500, 6_500, 10_000];
const DEFAULT_MAX_DURATION_MS: u32 = 12_000;
const PUSH_CAP: usize = 64;

pub(crate) enum Chunk {
    F32 {
        samples: Vec<f32>,
        sample_rate: u32,
        channels: u16,
    },
    I16 {
        samples: Vec<i16>,
        sample_rate: u32,
        channels: u16,
    },
}

pub(crate) struct Shared {
    pub transport: Arc<dyn RecognizeTransport>,
    pub listener: Arc<dyn RecognizeListener>,
    pub schedule: [u32; 3],
    pub max_duration_ms: u32,
    pub locale: Mutex<String>,
    pub state: Mutex<RecognizeClientState>,
    pub active: Mutex<Active>,
}

#[derive(Default)]
pub(crate) struct Active {
    pub generation: u64,
    pub task: Option<AbortHandle>,
    pub tx: Option<mpsc::Sender<Chunk>>,
}

#[derive(uniffi::Object)]
pub struct RecognizeClient {
    shared: Arc<Shared>,
    executor: Option<Runtime>,
}

impl Drop for RecognizeClient {
    fn drop(&mut self) {
        self.stop_inner();
        if let Some(rt) = self.executor.take() {
            rt.shutdown_background();
        }
    }
}

#[uniffi::export]
impl RecognizeClient {
    #[uniffi::constructor]
    pub fn new(
        config: RecognizeClientConfig,
        transport: Arc<dyn RecognizeTransport>,
        listener: Arc<dyn RecognizeListener>,
    ) -> Result<Arc<Self>, RecognizeFfiError> {
        let executor = Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("sc-recognize-ffi")
            .enable_all()
            .build()
            .map_err(|err| RecognizeFfiError::Runtime {
                reason: err.to_string(),
            })?;

        let schedule = parse_schedule(&config.probe_schedule_ms);
        let max_duration_ms = if config.max_duration_ms == 0 {
            DEFAULT_MAX_DURATION_MS
        } else {
            config.max_duration_ms
        };
        let locale = if config.locale.trim().is_empty() {
            "en".to_string()
        } else {
            config.locale
        };

        Ok(Arc::new(Self {
            shared: Arc::new(Shared {
                transport,
                listener,
                schedule,
                max_duration_ms,
                locale: Mutex::new(locale),
                state: Mutex::new(RecognizeClientState::default()),
                active: Mutex::new(Active::default()),
            }),
            executor: Some(executor),
        }))
    }

    pub fn start(&self) {
        let Some(rt) = &self.executor else {
            return;
        };
        let (tx, rx) = mpsc::channel(PUSH_CAP);
        let generation = {
            let mut active = self
                .shared
                .active
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            active.generation = active.generation.wrapping_add(1);
            if let Some(task) = active.task.take() {
                task.abort();
            }
            active.tx = Some(tx);
            active.generation
        };

        set_state(
            &self.shared,
            RecognizeClientState {
                phase: RecognizeClientPhase::Listening,
                elapsed_ms: 0,
                attempt: 0,
                matched: None,
                match_json: None,
                error_code: None,
                error_message: None,
            },
        );

        let shared = self.shared.clone();
        let handle = rt
            .spawn(runner::run_loop(shared, generation, rx))
            .abort_handle();
        let mut active = self
            .shared
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if active.generation == generation {
            active.task = Some(handle);
        } else {
            handle.abort();
        }
    }

    pub fn stop(&self) {
        self.stop_inner();
        set_state(&self.shared, RecognizeClientState::default());
    }

    pub fn push_pcm_i16(&self, samples: Vec<i16>, sample_rate: u32, channels: u16) {
        if samples.is_empty() || sample_rate == 0 {
            return;
        }
        let tx = self
            .shared
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .tx
            .clone();
        if let Some(tx) = tx {
            let _ = tx.try_send(Chunk::I16 {
                samples,
                sample_rate,
                channels,
            });
        }
    }

    pub fn push_pcm_f32(&self, samples: Vec<f32>, sample_rate: u32, channels: u16) {
        if samples.is_empty() || sample_rate == 0 {
            return;
        }
        let tx = self
            .shared
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .tx
            .clone();
        if let Some(tx) = tx {
            let _ = tx.try_send(Chunk::F32 {
                samples,
                sample_rate,
                channels,
            });
        }
    }

    pub fn set_locale(&self, locale: String) {
        if !locale.trim().is_empty() {
            *self
                .shared
                .locale
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = locale;
        }
    }

    pub fn state(&self) -> RecognizeClientState {
        self.shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl RecognizeClient {
    fn stop_inner(&self) {
        let mut active = self
            .shared
            .active
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        active.generation = active.generation.wrapping_add(1);
        if let Some(task) = active.task.take() {
            task.abort();
        }
        active.tx = None;
    }
}

fn parse_schedule(raw: &[u32]) -> [u32; 3] {
    if raw.len() >= 3 {
        [raw[0], raw[1], raw[2]]
    } else {
        DEFAULT_SCHEDULE
    }
}

pub(crate) fn set_state(shared: &Shared, next: RecognizeClientState) {
    *shared.state.lock().unwrap_or_else(PoisonError::into_inner) = next.clone();
    shared
        .listener
        .on_event(RecognizeClientEvent::State { state: next });
}
