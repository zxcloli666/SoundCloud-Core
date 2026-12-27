use std::io::SeekFrom;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use tokio::fs::OpenOptions;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

use super::route::{Answer, Miss, SourceRoute};
use super::state::{AudioReel, Gap};
use super::stream::{AudioStream, UnclaimedReel};
use crate::audio::{MIN_AUDIO_SIZE, SNIFF_LEN, has_audio_magic, is_valid_audio};
use crate::progress::Reporter;

const MAX_TRIES: usize = 3;
const CHUNK_TIMEOUT: Duration = Duration::from_secs(15);
const LOOK_EVERY: Duration = Duration::from_millis(50);
const SPEED_MIN_BYTES: u64 = 16 * 1024;
const SPEED_MIN_ELAPSED: Duration = Duration::from_millis(50);
const SLOW_WARMUP: Duration = Duration::from_secs(2);
const SLOW_HOP_BPS: u64 = 32 * 1024;
const REPORT_STEP_BYTES: u64 = 32 * 1024;

enum Away {
    Abort,
    Preempt,
}

enum PullDone {
    RangeDone,
    ChunkedEof(u64),
    ShortCut,
}

pub(crate) async fn open_http_reel(
    reel: Arc<AudioReel>,
    route: SourceRoute,
    reporter: Reporter,
    receiving: Arc<AtomicBool>,
) -> Result<AudioStream, String> {
    let unclaimed = UnclaimedReel::new(reel.clone());
    let loader_reel = reel.clone();
    tokio::spawn(async move {
        run_http_loader(loader_reel, route, reporter, receiving).await;
    });
    reel.opened().await?;
    unclaimed.into_stream()
}

async fn run_http_loader(
    reel: Arc<AudioReel>,
    mut route: SourceRoute,
    reporter: Reporter,
    receiving: Arc<AtomicBool>,
) {
    let mut tries = 0usize;
    let mut last_report = 0u64;
    loop {
        if reel.is_done() {
            return;
        }
        if reel.should_abort() {
            reel.abort_and_cleanup().await;
            return;
        }
        let Some(gap) = reel.gap() else {
            if let Some(total) = reel.total()
                && reel.have_complete(total)
            {
                reel.finish_and_commit(total).await;
            } else if reel.should_abort() {
                reel.abort_and_cleanup().await;
            }
            return;
        };
        let at = AtomicU64::new(gap.start);
        let outcome = tokio::select! {
            res = pull_gap(&reel, &mut route, &gap, &at, &reporter, &receiving, &mut last_report) => {
                Ok(res)
            }
            away = called_away(&reel, &gap, &at) => Err(away),
        };
        match outcome {
            Err(Away::Abort) => {
                reel.abort_and_cleanup().await;
                return;
            }
            Err(Away::Preempt) => {
                tries = 0;
            }
            Ok(Ok(PullDone::ChunkedEof(final_len))) => {
                reel.finish_and_commit(final_len).await;
                return;
            }
            Ok(Ok(PullDone::RangeDone)) => {
                tries = 0;
                if let Some(total) = reel.total()
                    && reel.have_complete(total)
                {
                    reel.finish_and_commit(total).await;
                    return;
                }
            }
            Ok(Ok(PullDone::ShortCut)) => {
                tries = 0;
                route.advance_hop();
            }
            Ok(Err(Miss::SlowHop)) => {
                tries = 0;
                route.advance_hop();
            }
            Ok(Err(Miss::Stop(err))) => {
                reel.fail(err).await;
                return;
            }
            Ok(Err(Miss::Next(err))) => {
                let landed = at.load(Ordering::Relaxed) > gap.start;
                if landed && reel.supports_range() {
                    tries = 0;
                    route.advance_hop();
                } else {
                    tries += 1;
                    route.advance_hop();
                    if tries >= MAX_TRIES {
                        reel.fail(err).await;
                        return;
                    }
                }
            }
        }
    }
}

async fn pull_gap(
    reel: &AudioReel,
    route: &mut SourceRoute,
    gap: &Gap,
    at: &AtomicU64,
    reporter: &Reporter,
    receiving: &AtomicBool,
    last_report: &mut u64,
) -> Result<PullDone, Miss> {
    reel.inc_range_requests();
    let answer = route.ask(gap, reel.is_opened()).await?;
    let Answer {
        hop,
        response,
        start,
        expected_len,
        total,
        supports_range,
        quality,
    } = answer;
    if let Some(quality) = quality {
        reel.set_quality(quality);
    }
    reel.learn(total, supports_range).map_err(Miss::Stop)?;
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&reel.part_path)
        .await
        .map_err(|err| Miss::Stop(format!("Cache create failed: {err}")))?;
    file.seek(SeekFrom::Start(start))
        .await
        .map_err(|err| Miss::Stop(format!("Cache seek failed: {err}")))?;

    let mut place = start;
    at.store(place, Ordering::Relaxed);
    receiving.store(true, Ordering::Relaxed);

    let body_started = Instant::now();
    let mut written = 0u64;
    let mut sniff = Vec::with_capacity(SNIFF_LEN);
    let mut body = response.bytes_stream();

    loop {
        let next = tokio::time::timeout(CHUNK_TIMEOUT, body.next()).await;
        let chunk = match next {
            Ok(Some(Ok(chunk))) => chunk,
            Ok(None) => break,
            Ok(Some(Err(err))) => {
                route.note_failed(hop.as_ref());
                return Err(Miss::Next(format!("body read: {err}")));
            }
            Err(_) => {
                route.note_failed(hop.as_ref());
                return Err(Miss::Next(format!("body stalled after {place} bytes")));
            }
        };
        if start == 0 && !reel.is_opened() && sniff.len() < SNIFF_LEN {
            let take = (SNIFF_LEN - sniff.len()).min(chunk.len());
            sniff.extend_from_slice(&chunk[..take]);
            if sniff.len() >= SNIFF_LEN && !has_audio_magic(&sniff) {
                return Err(Miss::Stop("Invalid audio data".into()));
            }
        }
        let end = place.saturating_add(chunk.len() as u64);
        if let Some(total) = total
            && end > total
        {
            return Err(Miss::Stop("body exceeds content length".into()));
        }
        file.write_all(&chunk)
            .await
            .map_err(|err| Miss::Stop(format!("Cache write failed: {err}")))?;
        file.flush()
            .await
            .map_err(|err| Miss::Stop(format!("Cache flush failed: {err}")))?;
        reel.landed(place..end);
        place = end;
        written = written.saturating_add(chunk.len() as u64);
        at.store(place, Ordering::Relaxed);

        let downloaded = reel.bytes_downloaded();
        let known_total = reel.total().unwrap_or(0);
        if downloaded.saturating_sub(*last_report) >= REPORT_STEP_BYTES
            || (known_total > 0 && downloaded >= known_total)
        {
            *last_report = downloaded;
            reporter.bytes(reel.source, downloaded, known_total);
        }

        if !reel.is_opened()
            && start == 0
            && sniff.len() >= SNIFF_LEN
            && has_audio_magic(&sniff)
            && (total.is_some() || place >= MIN_AUDIO_SIZE)
        {
            reel.mark_opened();
        }

        let elapsed = body_started.elapsed();
        if written >= SPEED_MIN_BYTES && elapsed >= SPEED_MIN_ELAPSED {
            let bps = (written as f64 / elapsed.as_secs_f64()) as u64;
            reel.record_speed(bps);
            if elapsed >= SLOW_WARMUP
                && supports_range
                && route.has_alternate_hop()
                && bps < SLOW_HOP_BPS
            {
                route.note_delivered(hop.as_ref(), written);
                return Err(Miss::SlowHop);
            }
        }
    }

    if written > 0 {
        let elapsed = body_started.elapsed().as_secs_f64().max(0.001);
        reel.record_speed((written as f64 / elapsed) as u64);
    }
    route.note_delivered(hop.as_ref(), written);

    if !reel.is_opened() {
        if !is_valid_audio(&sniff, place) {
            return Err(Miss::Stop("Invalid audio data".into()));
        }
        reel.mark_opened();
    }

    if !supports_range {
        if total.is_some_and(|total| place < total) {
            route.note_failed(hop.as_ref());
            return Err(Miss::Next(format!("truncated body at {place}")));
        }
        return Ok(PullDone::ChunkedEof(place));
    }
    if written == 0 {
        return Err(Miss::Next("empty range body".into()));
    }
    if expected_len.is_some_and(|want| written < want) {
        route.note_failed(hop.as_ref());
        return Ok(PullDone::ShortCut);
    }
    Ok(PullDone::RangeDone)
}

async fn called_away(reel: &AudioReel, gap: &Gap, at: &AtomicU64) -> Away {
    loop {
        if reel.should_abort() || reel.is_failed() {
            return Away::Abort;
        }
        if reel.asks_elsewhere(gap, at.load(Ordering::Relaxed)) {
            return Away::Preempt;
        }
        let _ = tokio::time::timeout(LOOK_EVERY, reel.poke.notified()).await;
    }
}
