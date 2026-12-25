use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use sc_audio_fp::CaptureAccumulator;
use tokio::sync::mpsc;
use tokio::time::{Instant, interval};

use crate::platform::RecognizeNetError;
use crate::types::{
    RecognizeClientEvent, RecognizeClientPhase, RecognizeProbeRequest, RecognizeTransportResponse,
};

use super::outcome::{MAX_ATTEMPTS, finish_simple, handle_outcome, is_current, update_elapsed};
use super::{Chunk, Shared};

const LEVEL_INTERVAL_MS: u64 = 35;
const TICK_INTERVAL_MS: u64 = 100;

type ProbeFut = Pin<
    Box<dyn Future<Output = (u8, Result<RecognizeTransportResponse, RecognizeNetError>)> + Send>,
>;

pub(crate) async fn run_loop(shared: Arc<Shared>, generation: u64, mut rx: mpsc::Receiver<Chunk>) {
    let mut acc = CaptureAccumulator::new();
    let started = Instant::now();
    let level_step = Duration::from_millis(LEVEL_INTERVAL_MS);
    let mut last_level = Instant::now()
        .checked_sub(level_step)
        .unwrap_or_else(Instant::now);
    let mut ticker = interval(Duration::from_millis(TICK_INTERVAL_MS));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let mut next_attempt = 1u8;
    let mut next_probe_ms = shared.schedule[0];
    let mut in_flight: Option<ProbeFut> = None;

    loop {
        if !is_current(&shared, generation) {
            return;
        }
        if in_flight.is_none() && next_attempt <= MAX_ATTEMPTS && acc.elapsed_ms() >= next_probe_ms
        {
            in_flight = Some(launch_probe(&shared, generation, next_attempt, &acc));
        }

        tokio::select! {
            chunk = rx.recv() => {
                let Some(chunk) = chunk else {
                    finish_simple(&shared, generation, RecognizeClientPhase::NoMatch);
                    return;
                };
                let level = match chunk {
                    Chunk::F32 { samples, sample_rate, channels } => acc.push_f32(&samples, sample_rate, channels),
                    Chunk::I16 { samples, sample_rate, channels } => acc.push_i16(&samples, sample_rate, channels),
                };
                if last_level.elapsed() >= level_step {
                    shared.listener.on_event(RecognizeClientEvent::Level { level: level.into() });
                    last_level = Instant::now();
                }
            }
            (attempt, outcome) = poll_opt(&mut in_flight), if in_flight.is_some() => {
                in_flight = None;
                if handle_outcome(&shared, generation, attempt, outcome, acc.elapsed_ms(), &mut next_attempt, &mut next_probe_ms) {
                    return;
                }
            }
            _ = ticker.tick() => {
                let wall_ms = started.elapsed().as_millis().min(u32::MAX as u128) as u32;
                let shown_ms = acc.elapsed_ms().max(wall_ms).min(shared.max_duration_ms);
                update_elapsed(&shared, generation, shown_ms);
                if wall_ms >= shared.max_duration_ms {
                    if let Some(pending) = in_flight.take() {
                        let (attempt, outcome) = pending.await;
                        let _ = handle_outcome(&shared, generation, attempt, outcome, acc.elapsed_ms(), &mut next_attempt, &mut next_probe_ms);
                    }
                    if is_current(&shared, generation) {
                        finish_simple(&shared, generation, RecognizeClientPhase::NoMatch);
                    }
                    return;
                }
            }
        }
    }
}

fn launch_probe(
    shared: &Arc<Shared>,
    generation: u64,
    attempt: u8,
    acc: &CaptureAccumulator,
) -> ProbeFut {
    if is_current(shared, generation) {
        let mut st = shared.state.lock().unwrap_or_else(PoisonError::into_inner);
        st.phase = RecognizeClientPhase::Matching;
        st.attempt = attempt;
        st.elapsed_ms = acc.elapsed_ms().max(st.elapsed_ms);
        let snap = st.clone();
        drop(st);
        shared
            .listener
            .on_event(RecognizeClientEvent::State { state: snap });
    }
    let probe = acc.build_probe();
    let locale = shared
        .locale
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let req = RecognizeProbeRequest {
        attempt,
        duration_ms: probe.duration_ms,
        locale,
        shazam_uri: probe.shazam_uri,
        local_fp: probe.local_fp,
    };
    let transport = shared.transport.clone();
    Box::pin(async move { (attempt, transport.send_probe(req).await) })
}

async fn poll_opt(
    slot: &mut Option<ProbeFut>,
) -> (u8, Result<RecognizeTransportResponse, RecognizeNetError>) {
    match slot.as_mut() {
        Some(fut) => fut.await,
        None => std::future::pending().await,
    }
}
