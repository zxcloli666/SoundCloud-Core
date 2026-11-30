use std::sync::mpsc::{RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use rodio::mixer::Mixer;

use super::sink::DeviceSink;

const TICK: Duration = Duration::from_millis(20);
const RATE: f64 = 44_100.0;
const MAX_CATCH_UP_FRAMES: u64 = 44_100 / 2;

pub enum Output {
    Device(DeviceSink),
    Silent {
        mixer: Mixer,
        voice: Mixer,
        _stop: Sender<()>,
    },
}

impl Output {
    pub fn silent() -> Self {
        let (mixer, mut source) = rodio::mixer::mixer(rodio::nz!(2), rodio::nz!(44_100));
        let (voice, mut speech) = rodio::mixer::mixer(rodio::nz!(2), rodio::nz!(44_100));
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
        std::thread::Builder::new()
            .name("audio-silent-output".into())
            .spawn(move || {
                let started = Instant::now();
                let mut produced = 0u64;
                while stop_rx.recv_timeout(TICK) == Err(RecvTimeoutError::Timeout) {
                    let due = (started.elapsed().as_secs_f64() * RATE) as u64;
                    let frames = (due - produced).min(MAX_CATCH_UP_FRAMES);
                    produced = due;
                    for _ in 0..frames * 2 {
                        source.next();
                        speech.next();
                    }
                }
            })
            .ok();
        Output::Silent {
            mixer,
            voice,
            _stop: stop_tx,
        }
    }

    pub fn mixer(&self) -> &Mixer {
        match self {
            Output::Device(sink) => sink.mixer(),
            Output::Silent { mixer, .. } => mixer,
        }
    }

    pub fn voice(&self) -> &Mixer {
        match self {
            Output::Device(sink) => sink.voice(),
            Output::Silent { voice, .. } => voice,
        }
    }

    pub fn is_silent(&self) -> bool {
        matches!(self, Output::Silent { .. })
    }
}
