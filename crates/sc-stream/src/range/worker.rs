use std::sync::Arc;

use tokio::task::JoinSet;

use super::Shared;
use crate::error::{Result, StreamError};
use crate::fetcher::{FetchedChunk, SegmentFetcher};
use crate::range_set::RangeSet;

const MAX_CONCURRENT_RANGES: usize = 3;

pub(super) async fn run_range_loop(
    shared: Arc<Shared>,
    fetcher: Arc<dyn SegmentFetcher>,
    url: String,
    chunk_size: u64,
) {
    let mut tasks: JoinSet<(u64, u64, Result<FetchedChunk>)> = JoinSet::new();

    loop {
        let mut completed = false;
        let mut spawns: Vec<(u64, u64)> = Vec::new();
        {
            let mut state = shared.state.lock().unwrap();
            if state.ranges.is_complete(shared.total_len) {
                completed = true;
            } else {
                if state.active.len() < MAX_CONCURRENT_RANGES
                    && let Some(seek_off) = state.priority_offset
                    && state.ranges.available_from(seek_off) == 0
                    && !is_active(&state.active, seek_off)
                    && let Some(range) = pick_uncovered_chunk(
                        &state.ranges,
                        &state.active,
                        seek_off,
                        shared.total_len,
                        chunk_size,
                    )
                {
                    state.active.push(range);
                    spawns.push(range);
                }
                if state.active.is_empty()
                    && let Some(range) = pick_uncovered_chunk(
                        &state.ranges,
                        &state.active,
                        0,
                        shared.total_len,
                        chunk_size,
                    )
                {
                    state.active.push(range);
                    spawns.push(range);
                }
            }
        }

        if completed {
            tasks.abort_all();
            finalize_range(&shared);
            return;
        }

        for (start, end) in spawns {
            let f = Arc::clone(&fetcher);
            let u = url.clone();
            tasks.spawn(async move {
                let res = f
                    .fetch(&u, Some((start, Some(end - 1))))
                    .await
                    .and_then(|chunk| chunk.ensure_success(&u));
                (start, end, res)
            });
        }

        if tasks.is_empty() {
            shared.wake_bg.notified().await;
            continue;
        }

        tokio::select! {
            biased;
            _ = shared.wake_bg.notified() => {}
            Some(joined) = tasks.join_next() => {
                let (start, end, res) = match joined {
                    Ok(v) => v,
                    Err(err) => {
                        tasks.abort_all();
                        fail_range(&shared, format!("range task failed: {err}"));
                        return;
                    }
                };
                {
                    let mut state = shared.state.lock().unwrap();
                    state.active.retain(|&r| r != (start, end));
                }
                let chunk = match res {
                    Ok(c) => c,
                    Err(err) => {
                        tasks.abort_all();
                        fail_range(&shared, err.to_string());
                        return;
                    }
                };
                if chunk.data.is_empty() {
                    tasks.abort_all();
                    fail_range(&shared, StreamError::Transport("empty range response".into()).to_string());
                    return;
                }
                if let Err(err) = apply_chunk(&shared, start, &chunk) {
                    tasks.abort_all();
                    fail_range(&shared, err.to_string());
                    return;
                }
                shared.ready.notify_all();
            }
        }
    }
}

fn apply_chunk(shared: &Shared, requested_start: u64, chunk: &FetchedChunk) -> Result<()> {
    let write_start = if chunk.status == 200 {
        0
    } else {
        chunk.content_range_start.unwrap_or(requested_start)
    };
    if write_start >= shared.total_len {
        return Err(StreamError::Transport(
            "range offset past end of stream".into(),
        ));
    }
    let max_write = (shared.total_len - write_start) as usize;
    let slice = &chunk.data[..chunk.data.len().min(max_write)];
    shared.part.write_at(write_start, slice)?;

    let written_end = write_start + slice.len() as u64;
    if chunk.status == 200 && written_end < shared.total_len {
        return Err(StreamError::Transport(
            "HTTP 200 response shorter than expected total length".into(),
        ));
    }

    let mut state = shared.state.lock().unwrap();
    state.ranges.insert(write_start, written_end);
    if let Some(seek_off) = state.priority_offset
        && state.ranges.available_from(seek_off) > 0
    {
        state.priority_offset = None;
    }
    Ok(())
}

fn is_active(active: &[(u64, u64)], offset: u64) -> bool {
    active.iter().any(|&(s, e)| offset >= s && offset < e)
}

fn pick_uncovered_chunk(
    ranges: &RangeSet,
    active: &[(u64, u64)],
    from: u64,
    total_len: u64,
    chunk_size: u64,
) -> Option<(u64, u64)> {
    let mut combined = ranges.clone();
    for &(s, e) in active {
        combined.insert(s, e);
    }
    let (gap_start, gap_end) = combined.next_gap(from, total_len)?;
    let end = gap_end.min(gap_start.saturating_add(chunk_size));
    Some((gap_start, end))
}

pub(super) fn finalize_range(shared: &Shared) {
    let outcome = match &shared.cache {
        Some((cache, key)) => cache
            .commit_part(key, &shared.part)
            .map_err(|err| err.to_string()),
        None => Ok(shared.part.path()),
    };
    {
        let mut state = shared.state.lock().unwrap();
        state.finished = true;
    }
    let _ = shared.complete_tx.send(Some(outcome));
    shared.ready.notify_all();
}

fn fail_range(shared: &Shared, message: String) {
    {
        let mut state = shared.state.lock().unwrap();
        state.error = Some(message.clone());
    }
    let _ = shared.complete_tx.send(Some(Err(message)));
    shared.ready.notify_all();
}
