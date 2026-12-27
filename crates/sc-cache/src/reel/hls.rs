use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use base64::Engine as _;
use bytes::Bytes;
use sc_net::Net;
use sc_net::wreq::Client;
use tokio::fs::File;
use tokio::io::AsyncWriteExt;
use tokio::task::JoinHandle;

use super::state::AudioReel;
use super::stream::{AudioStream, UnclaimedReel};
use crate::audio::{SNIFF_LEN, has_audio_magic, is_valid_audio};
use crate::ports::Decryptor;
use crate::progress::Reporter;
use crate::sources::hls::{PREFETCH_SEGMENTS, fetch_bytes, parse_m3u8};

type Fetch = JoinHandle<Result<Bytes, String>>;

pub(crate) async fn open_hls_reel(
    client: Client,
    m3u8_url: String,
    reel: Arc<AudioReel>,
    reporter: Reporter,
    receiving: Arc<AtomicBool>,
) -> Result<AudioStream, String> {
    let unclaimed = UnclaimedReel::new(reel.clone());
    let playlist = fetch_bytes(&client, &m3u8_url).await?;
    let (init_url, segments) = parse_m3u8(&String::from_utf8_lossy(&playlist), &m3u8_url);
    if segments.is_empty() {
        return Err("No segments found in m3u8".into());
    }

    let mut file = File::create(&reel.part_path)
        .await
        .map_err(|err| format!("Cache create failed: {err}"))?;
    let mut offset = 0u64;
    let mut head = Vec::with_capacity(SNIFF_LEN);

    if let Some(init) = &init_url {
        let data = fetch_bytes(&client, init).await?;
        if data.windows(4).any(|window| window == b"enca") {
            return Err("unsupported stream".into());
        }
        collect_head(&mut head, &data);
        write_flush(&mut file, &data).await?;
        offset += data.len() as u64;
    }

    let first = fetch_bytes(&client, &segments[0]).await?;
    collect_head(&mut head, &first);
    write_flush(&mut file, &first).await?;
    offset += first.len() as u64;

    finish_open(
        unclaimed, file, offset, &head, client, segments, reel, reporter, receiving, None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn open_encrypted_hls_reel(
    net: Net,
    decryptor: Arc<dyn Decryptor>,
    init_b64: String,
    segments: Vec<String>,
    key_b64: String,
    reel: Arc<AudioReel>,
    reporter: Reporter,
    receiving: Arc<AtomicBool>,
) -> Result<AudioStream, String> {
    if segments.is_empty() {
        return Err("No segments found in encrypted HLS".into());
    }
    let unclaimed = UnclaimedReel::new(reel.clone());
    let b64 = base64::engine::general_purpose::STANDARD;
    let init = b64
        .decode(&init_b64)
        .map_err(|err| format!("init: {err}"))?;
    let key_bytes = b64.decode(&key_b64).map_err(|err| format!("key: {err}"))?;
    let key: [u8; 16] = key_bytes
        .try_into()
        .map_err(|bytes: Vec<u8>| format!("key length {}", bytes.len()))?;

    let client = net.media_client().clone();
    let first_raw = fetch_bytes(&client, &segments[0]).await?;
    let first = decryptor.decrypt_segment(&first_raw, &key)?;

    let mut file = File::create(&reel.part_path)
        .await
        .map_err(|err| format!("Cache create failed: {err}"))?;
    let mut head = Vec::with_capacity(SNIFF_LEN);
    collect_head(&mut head, &init);
    collect_head(&mut head, &first);
    write_flush(&mut file, &init).await?;
    write_flush(&mut file, &first).await?;
    let offset = (init.len() + first.len()) as u64;

    finish_open(
        unclaimed,
        file,
        offset,
        &head,
        client,
        segments,
        reel,
        reporter,
        receiving,
        Some((decryptor, key)),
    )
}

#[allow(clippy::too_many_arguments)]
fn finish_open(
    unclaimed: UnclaimedReel,
    file: File,
    offset: u64,
    head: &[u8],
    client: Client,
    segments: Vec<String>,
    reel: Arc<AudioReel>,
    reporter: Reporter,
    receiving: Arc<AtomicBool>,
    crypto: Option<(Arc<dyn Decryptor>, [u8; 16])>,
) -> Result<AudioStream, String> {
    validate_initial(head, offset, segments.len())?;
    receiving.store(true, Ordering::Relaxed);
    reel.learn(None, false)?;
    reel.landed(0..offset);
    report_segment(&reporter, &reel, 1, segments.len(), offset);
    reel.mark_opened();

    let stream = unclaimed.into_stream()?;
    if segments.len() == 1 {
        let done_reel = reel.clone();
        tokio::spawn(async move {
            done_reel.finish_and_commit(offset).await;
        });
        return Ok(stream);
    }

    let total_segments = segments.len();
    let rest: Vec<String> = segments.into_iter().skip(1).collect();
    tokio::spawn(async move {
        pump_segments(
            file,
            offset,
            client,
            rest,
            total_segments,
            reel,
            reporter,
            crypto,
        )
        .await;
    });
    Ok(stream)
}

#[allow(clippy::too_many_arguments)]
async fn pump_segments(
    mut file: File,
    mut offset: u64,
    client: Client,
    segments: Vec<String>,
    total_segments: usize,
    reel: Arc<AudioReel>,
    reporter: Reporter,
    crypto: Option<(Arc<dyn Decryptor>, [u8; 16])>,
) {
    let mut inflight: Vec<Fetch> = Vec::new();
    let mut next = 0usize;
    let mut fetched = 1usize;
    fill_prefetch(&mut inflight, &mut next, &client, &segments);

    while !inflight.is_empty() {
        if reel.should_abort() || reel.is_failed() {
            abort_inflight(inflight);
            reel.abort_and_cleanup().await;
            return;
        }
        let handle = inflight.remove(0);
        let Some(got) = await_or_abort(handle, &reel).await else {
            abort_inflight(inflight);
            reel.abort_and_cleanup().await;
            return;
        };
        let raw = match got {
            Ok(raw) => raw,
            Err(err) => {
                abort_inflight(inflight);
                reel.fail(err).await;
                return;
            }
        };
        let data = match &crypto {
            Some((decryptor, key)) => match decryptor.decrypt_segment(&raw, key) {
                Ok(plain) => plain,
                Err(err) => {
                    abort_inflight(inflight);
                    reel.fail(err).await;
                    return;
                }
            },
            None => raw.to_vec(),
        };
        if let Err(err) = write_flush(&mut file, &data).await {
            abort_inflight(inflight);
            reel.fail(err).await;
            return;
        }
        let end = offset + data.len() as u64;
        reel.landed(offset..end);
        offset = end;
        fetched += 1;
        report_segment(&reporter, &reel, fetched, total_segments, offset);
        fill_prefetch(&mut inflight, &mut next, &client, &segments);
    }
    reel.finish_and_commit(offset).await;
}

async fn await_or_abort(mut handle: Fetch, reel: &AudioReel) -> Option<Result<Bytes, String>> {
    loop {
        if reel.should_abort() || reel.is_failed() {
            handle.abort();
            return None;
        }
        tokio::select! {
            res = &mut handle => {
                return Some(match res {
                    Ok(Ok(bytes)) => Ok(bytes),
                    Ok(Err(err)) => Err(format!("segment download: {err}")),
                    Err(err) => Err(format!("segment task panic: {err}")),
                });
            }
            () = reel.poke.notified() => {}
        }
    }
}

fn fill_prefetch(inflight: &mut Vec<Fetch>, next: &mut usize, client: &Client, urls: &[String]) {
    while *next < urls.len() && inflight.len() < PREFETCH_SEGMENTS {
        let client = client.clone();
        let url = urls[*next].clone();
        inflight.push(tokio::spawn(
            async move { fetch_bytes(&client, &url).await },
        ));
        *next += 1;
    }
}

fn abort_inflight(inflight: Vec<Fetch>) {
    for handle in inflight {
        handle.abort();
    }
}

fn collect_head(head: &mut Vec<u8>, bytes: &[u8]) {
    if head.len() < SNIFF_LEN {
        let take = (SNIFF_LEN - head.len()).min(bytes.len());
        head.extend_from_slice(&bytes[..take]);
    }
}

fn validate_initial(head: &[u8], len: u64, segment_count: usize) -> Result<(), String> {
    let valid = if segment_count == 1 {
        is_valid_audio(head, len)
    } else {
        has_audio_magic(head)
    };
    if !valid {
        return Err("Invalid audio data".into());
    }
    Ok(())
}

async fn write_flush(file: &mut File, data: &[u8]) -> Result<(), String> {
    file.write_all(data)
        .await
        .map_err(|err| format!("Cache write failed: {err}"))?;
    file.flush()
        .await
        .map_err(|err| format!("Cache flush failed: {err}"))
}

fn report_segment(
    reporter: &Reporter,
    reel: &AudioReel,
    fetched: usize,
    total_segments: usize,
    bytes: u64,
) {
    let estimated = if fetched == 0 {
        0
    } else {
        bytes.saturating_mul(total_segments as u64) / fetched as u64
    };
    reporter.bytes(reel.source, bytes, estimated);
}
