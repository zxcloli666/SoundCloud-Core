use std::io::SeekFrom;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use sc_net::wreq::header::{CONTENT_RANGE, RANGE};
use sc_net::wreq::redirect::Policy;
use sc_net::wreq::{Method, Response, StatusCode};
use sc_net::{Fail, Hop, Net, Role};
use tokio::fs::OpenOptions;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

use crate::reel::{Gap, Reel};

pub const MAX_BYTES: u64 = 60 * 1024 * 1024;
const SOURCE: &str = "video";

#[derive(Clone, Copy, Debug)]
pub struct FetchTiming {
    pub headers_timeout: Duration,
    pub hedge_after: Duration,
    pub chunk_timeout: Duration,
}

impl Default for FetchTiming {
    fn default() -> Self {
        Self {
            headers_timeout: Duration::from_secs(15),
            hedge_after: Duration::from_secs(2),
            chunk_timeout: Duration::from_secs(10),
        }
    }
}

pub enum Miss {
    Next(String),
    Stop(String),
}

pub struct Answer {
    hop: Hop,
    response: Response,
    start: u64,
    total: u64,
}

pub async fn ask(net: &Net, reel: &Reel, gap: &Gap, timing: FetchTiming) -> Result<Answer, String> {
    let mut hops = net.edge().plan(&reel.url).into_iter().enumerate();
    let mut asks = FuturesUnordered::new();
    let mut errors = Vec::new();
    loop {
        if asks.is_empty() {
            let Some((index, hop)) = hops.next() else {
                return Err(told(&errors));
            };
            asks.push(answer(net, hop, Role::of_index(index), gap, timing));
        }
        tokio::select! {
            Some(came) = asks.next() => match came {
                Ok(answer) => return Ok(answer),
                Err(Miss::Stop(err)) => return Err(err),
                Err(Miss::Next(err)) => errors.push(err),
            },
            () = tokio::time::sleep(timing.hedge_after), if hops.len() > 0 => {
                if let Some((_, hop)) = hops.next() {
                    asks.push(answer(net, hop, Role::Hedge, gap, timing));
                }
            }
        }
    }
}

pub async fn pull(
    net: &Net,
    answer: Answer,
    reel: &Reel,
    at: &AtomicU64,
    timing: FetchTiming,
) -> Result<(), Miss> {
    let Answer {
        hop,
        response,
        start,
        total,
    } = answer;
    if total == 0 || total > MAX_BYTES {
        return Err(Miss::Stop(format!("{total} bytes")));
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(reel.part())
        .await
        .map_err(|err| Miss::Stop(err.to_string()))?;
    reel.learn(total).map_err(Miss::Stop)?;
    at.store(start, Ordering::Relaxed);
    let saved = save(file, response, reel, at, total, timing).await;
    let bytes = at.load(Ordering::Relaxed).saturating_sub(start);
    if matches!(saved, Err(Miss::Next(_))) {
        net.edge().note_hop(&hop, false);
    } else {
        net.edge().note_hop_delivered(&hop, bytes);
    }
    if bytes > 0 {
        return Ok(());
    }
    saved.and(Err(Miss::Next("empty body".into())))
}

async fn answer(
    net: &Net,
    hop: Hop,
    role: Role,
    gap: &Gap,
    timing: FetchTiming,
) -> Result<Answer, Miss> {
    let next = |err: String| Miss::Next(format!("{}: {err}", hop.tier_label()));
    let response = send(net, &hop, role, gap, timing).await.map_err(next)?;
    let status = response.status();
    if !net.edge().hop_ok(&hop, &response) {
        return Err(next(format!("HTTP {status}")));
    }
    net.edge().note_hop(&hop, status.as_u16() < 500);
    if matches!(status.as_u16(), 404 | 410) {
        return Err(Miss::Stop(format!("HTTP {status}")));
    }
    if !status.is_success() {
        return Err(next(format!("HTTP {status}")));
    }
    let Some((start, total)) = placed(&response, gap) else {
        return Err(next("no size".into()));
    };
    Ok(Answer {
        hop,
        response,
        start,
        total,
    })
}

async fn send(
    net: &Net,
    hop: &Hop,
    role: Role,
    gap: &Gap,
    timing: FetchTiming,
) -> Result<Response, String> {
    let (request, flight) = net
        .tracer()
        .begin(net.media_client(), Method::GET, hop, role, SOURCE);
    let request = request
        .redirect(Policy::none())
        .header(RANGE, range_of(gap));
    match tokio::time::timeout(timing.headers_timeout, net.pro().send(request, false)).await {
        Ok(Ok(response)) => {
            flight.answered(response.status().as_u16(), 0);
            Ok(response)
        }
        Ok(Err(err)) => {
            flight.broke(&err);
            net.edge().note_hop(hop, false);
            net.relay_speed().failed(hop);
            Err(err.to_string())
        }
        Err(_) => {
            let fail = Fail::timeout_after(timing.headers_timeout.as_millis() as u32);
            flight.failed(fail.kind, fail.to_string());
            net.edge().note_hop(hop, false);
            Err(fail.to_string())
        }
    }
}

async fn save(
    mut file: tokio::fs::File,
    response: Response,
    reel: &Reel,
    at: &AtomicU64,
    total: u64,
    timing: FetchTiming,
) -> Result<(), Miss> {
    let local = |err: std::io::Error| Miss::Stop(err.to_string());
    let mut place = at.load(Ordering::Relaxed);
    file.seek(SeekFrom::Start(place)).await.map_err(local)?;
    let mut body = response.bytes_stream();
    loop {
        let chunk = match tokio::time::timeout(timing.chunk_timeout, body.next()).await {
            Err(_) => return Err(Miss::Next("body stalled".into())),
            Ok(None) => return Ok(()),
            Ok(Some(Err(err))) => return Err(Miss::Next(err.to_string())),
            Ok(Some(Ok(chunk))) => chunk,
        };
        let end = place.saturating_add(chunk.len() as u64);
        if end > total {
            return Err(Miss::Stop("body exceeds content length".into()));
        }
        file.write_all(&chunk).await.map_err(local)?;
        file.flush().await.map_err(local)?;
        reel.landed(place..end);
        place = end;
        at.store(place, Ordering::Relaxed);
    }
}

fn told(errors: &[String]) -> String {
    if errors.is_empty() {
        "no video route".into()
    } else {
        errors.join("; ")
    }
}

fn placed(response: &Response, gap: &Gap) -> Option<(u64, u64)> {
    if response.status() != StatusCode::PARTIAL_CONTENT {
        return response
            .content_length()
            .filter(|total| *total > 0)
            .map(|total| (0, total));
    }
    let value = response.headers().get(CONTENT_RANGE)?.to_str().ok()?;
    content_range(value).filter(|(start, _)| *start == gap.start)
}

fn range_of(gap: &Gap) -> String {
    match gap.end {
        Some(end) => format!("bytes={}-{}", gap.start, end - 1),
        None => format!("bytes={}-", gap.start),
    }
}

fn content_range(value: &str) -> Option<(u64, u64)> {
    let (span, total) = value.trim().strip_prefix("bytes ")?.split_once('/')?;
    let (start, end) = span.split_once('-')?;
    let start: u64 = start.parse().ok()?;
    let end: u64 = end.parse().ok()?;
    let total: u64 = total.parse().ok()?;
    (total > 0 && start <= end && end < total).then_some((start, total))
}

#[cfg(test)]
mod tests {
    use super::{Gap, content_range, range_of};

    #[test]
    fn range_headers_and_content_range_parsing() {
        let closed = Gap {
            start: 10,
            end: Some(20),
            reader: 0,
        };
        let open = Gap {
            start: 0,
            end: None,
            reader: 0,
        };
        assert_eq!(range_of(&closed), "bytes=10-19");
        assert_eq!(range_of(&open), "bytes=0-");
        assert_eq!(content_range("bytes 10-19/100"), Some((10, 100)));
        assert_eq!(content_range("bytes 20-10/100"), None);
        assert_eq!(content_range("bytes 10-100/100"), None);
        assert_eq!(content_range("bytes */100"), None);
        assert_eq!(content_range("bytes 0-9/*"), None);
    }
}
