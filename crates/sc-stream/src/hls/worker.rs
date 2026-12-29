use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use sc_audio_diag::{AudioStats, AudioTraceRing, TraceKind};
use sc_cenc::{CencSession, decrypt_hls_aes128};
use tokio::sync::Mutex as AsyncMutex;
use tokio::task::JoinSet;

use super::Shared;
use crate::error::{Result, StreamError};
use crate::fetcher::SegmentFetcher;
use crate::m3u8::{PlaylistSegment, SegmentKey};

pub(super) struct SegmentCtx {
    pub fetcher: Arc<dyn SegmentFetcher>,
    pub cenc: Option<Arc<CencSession>>,
    pub keys: Arc<AsyncMutex<HashMap<String, [u8; 16]>>>,
    pub stats: Option<Arc<AudioStats>>,
    pub trace: Option<Arc<AudioTraceRing>>,
}

pub(super) async fn run_prefetch(
    shared: Arc<Shared>,
    ctx: Arc<SegmentCtx>,
    segments: Vec<PlaylistSegment>,
    concurrency: usize,
    mut written: u64,
) {
    let mut next_spawn = 1usize;
    let mut next_write = 1usize;
    let mut ready_buf: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
    let mut tasks: JoinSet<(usize, Result<Vec<u8>>)> = JoinSet::new();

    while next_spawn < segments.len() && tasks.len() < concurrency {
        let idx = next_spawn;
        let seg = segments[idx].clone();
        let c = Arc::clone(&ctx);
        tasks.spawn(async move { (idx, fetch_segment(&c, &seg, idx).await) });
        next_spawn += 1;
    }

    while let Some(joined) = tasks.join_next().await {
        let (idx, res) = match joined {
            Ok(pair) => pair,
            Err(err) => {
                tasks.abort_all();
                fail_stream(&shared, format!("prefetch task failed: {err}"));
                return;
            }
        };
        let bytes = match res {
            Ok(data) => data,
            Err(err) => {
                tasks.abort_all();
                fail_stream(&shared, err.to_string());
                return;
            }
        };
        ready_buf.insert(idx, bytes);

        while let Some(data) = ready_buf.remove(&next_write) {
            if let Err(err) = shared.part.write_at(written, &data) {
                tasks.abort_all();
                fail_stream(&shared, err.to_string());
                return;
            }
            written += data.len() as u64;
            if let Some(trace) = &shared.trace {
                trace.push(TraceKind::HlsSegment, next_write as u64, data.len() as u64);
            }
            next_write += 1;
            let is_last = next_write == segments.len();
            {
                let mut state = shared.state.lock().unwrap();
                state.written = written;
                if is_last {
                    state.finished = true;
                }
            }
            shared.ready.notify_all();
        }

        while next_spawn < segments.len() && tasks.len() + ready_buf.len() < concurrency {
            let spawn_idx = next_spawn;
            let seg = segments[spawn_idx].clone();
            let c = Arc::clone(&ctx);
            tasks.spawn(async move { (spawn_idx, fetch_segment(&c, &seg, spawn_idx).await) });
            next_spawn += 1;
        }
    }

    finalize_success(&shared);
}

pub(super) async fn fetch_segment(
    ctx: &SegmentCtx,
    seg: &PlaylistSegment,
    idx: usize,
) -> Result<Vec<u8>> {
    let chunk = ctx
        .fetcher
        .fetch(&seg.url, None)
        .await?
        .ensure_success(&seg.url)?;
    if let Some(session) = &ctx.cenc {
        return match session.decrypt_segment(&chunk.data) {
            Ok(plain) => {
                if let Some(stats) = &ctx.stats {
                    stats.record_cenc_ok();
                }
                Ok(plain)
            }
            Err(err) => {
                record_cenc_err(ctx, idx);
                Err(StreamError::Crypto(err))
            }
        };
    }

    match &seg.key {
        SegmentKey::None => Ok(chunk.data.to_vec()),
        SegmentKey::Aes128 { uri, iv } => {
            let key = load_aes_key(ctx, uri).await?;
            match decrypt_hls_aes128(&chunk.data, &key, iv) {
                Ok(plain) => {
                    if let Some(stats) = &ctx.stats {
                        stats.record_cenc_ok();
                    }
                    Ok(plain)
                }
                Err(err) => {
                    record_cenc_err(ctx, idx);
                    Err(StreamError::Crypto(err))
                }
            }
        }
        SegmentKey::SampleAes { .. } => Err(StreamError::Playlist(
            "SAMPLE-AES segment requires init map (#EXT-X-MAP) and cenc_key".into(),
        )),
    }
}

pub(super) fn finalize_success(shared: &Shared) {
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

fn fail_stream(shared: &Shared, message: String) {
    {
        let mut state = shared.state.lock().unwrap();
        state.error = Some(message.clone());
    }
    let _ = shared.complete_tx.send(Some(Err(message)));
    shared.ready.notify_all();
}

async fn load_aes_key(ctx: &SegmentCtx, uri: &str) -> Result<[u8; 16]> {
    if let Some(&cached) = ctx.keys.lock().await.get(uri) {
        return Ok(cached);
    }
    let chunk = ctx.fetcher.fetch(uri, None).await?.ensure_success(uri)?;
    let key: [u8; 16] = chunk.data.as_ref().try_into().map_err(|_| {
        StreamError::Playlist(format!(
            "AES-128 key must be 16 bytes, got {}",
            chunk.data.len()
        ))
    })?;
    ctx.keys.lock().await.insert(uri.to_owned(), key);
    Ok(key)
}

fn record_cenc_err(ctx: &SegmentCtx, idx: usize) {
    if let Some(stats) = &ctx.stats {
        stats.record_cenc_err();
    }
    if let Some(trace) = &ctx.trace {
        trace.push(TraceKind::CencError, idx as u64, 0);
    }
}
