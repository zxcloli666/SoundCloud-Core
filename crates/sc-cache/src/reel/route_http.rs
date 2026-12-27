use std::time::Duration;

use sc_net::wreq::header::{CONTENT_RANGE, RANGE};
use sc_net::wreq::redirect::Policy;
use sc_net::wreq::{Method, Response, StatusCode};
use sc_net::{Fail, Hop, Net, Role, Tier};

use super::route::{Answer, Miss};
use super::state::Gap;
use crate::audio::MIN_AUDIO_SIZE;
use crate::cache::Cache;
use crate::meta::PlaybackQuality;
use crate::sources::failure::http_failure;
use crate::storage::host_of;
use crate::write::DownloadError;

const CONNECT_TIMEOUT: Duration = Duration::from_millis(3_000);
const HEADERS_TIMEOUT: Duration = Duration::from_millis(5_000);
const RELAY_HEADERS_TIMEOUT: Duration = Duration::from_secs(15);
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(10);
const API_HEADERS_TIMEOUT: Duration = Duration::from_secs(15);
const FOLLOW: bool = false;

pub(crate) enum StorageErr {
    NotFound(String),
    Fatal(String),
    Retry { err: String, reached: bool },
}

pub(crate) async fn storage_attempt(
    cache: &Cache,
    idx: usize,
    hop: &Hop,
    role: Role,
    gap: &Gap,
) -> (usize, Result<Answer, StorageErr>) {
    let response = match send_storage(cache, hop, role, gap).await {
        Ok(response) => response,
        Err(fail) => {
            cache.net.edge().note_hop(hop, false);
            cache.net.relay_speed().failed(hop);
            return (
                idx,
                Err(StorageErr::Retry {
                    err: format!("{}: {fail}", hop.tier_label()),
                    reached: false,
                }),
            );
        }
    };
    if !cache.net.edge().hop_ok(hop, &response) {
        return (
            idx,
            Err(StorageErr::Retry {
                err: format!("{}: HTTP {}", hop.tier_label(), response.status()),
                reached: false,
            }),
        );
    }
    let status = response.status();
    cache.net.edge().note_hop(hop, status.as_u16() < 500);
    if matches!(status.as_u16(), 404 | 410) {
        return (idx, Err(StorageErr::NotFound(format!("HTTP {status}"))));
    }
    if !status.is_success() {
        return (
            idx,
            Err(StorageErr::Retry {
                err: format!("HTTP {status}"),
                reached: true,
            }),
        );
    }
    let parsed = match parse_answer(response, gap, Some(hop.clone()), None) {
        Ok(answer) => Ok(answer),
        Err(Miss::Stop(err)) => Err(StorageErr::Fatal(err)),
        Err(Miss::Next(err)) => Err(StorageErr::Retry { err, reached: true }),
        Err(Miss::SlowHop) => Err(StorageErr::Retry {
            err: "slow hop".into(),
            reached: true,
        }),
    };
    (idx, parsed)
}

async fn send_storage(cache: &Cache, hop: &Hop, role: Role, gap: &Gap) -> Result<Response, Fail> {
    let headers = match hop.tier {
        Tier::Relay => RELAY_HEADERS_TIMEOUT,
        _ => HEADERS_TIMEOUT,
    };
    let (request, flight) =
        cache
            .net
            .tracer()
            .begin(cache.net.media_client(), Method::GET, hop, role, "storage");
    let request = request
        .redirect(Policy::none())
        .header(RANGE, range_header(gap));
    let host = host_of(&hop.url).filter(|_| !cache.net.is_proxied(&hop.url));
    if let Some(host) = host {
        let budget = if cache.net.dns().trusts(&host) {
            CONNECT_TIMEOUT
        } else {
            RESOLVE_TIMEOUT
        };
        if let Err(fail) = cache.net.dns().ready(&host, budget).await {
            flight.failed(fail.kind, fail.to_string());
            return Err(fail);
        }
    }
    match tokio::time::timeout(headers, cache.net.pro().send(request, FOLLOW)).await {
        Ok(Ok(response)) => {
            flight.answered(response.status().as_u16(), 0);
            Ok(response)
        }
        Ok(Err(error)) => {
            let fail = Fail::of_wreq(&error);
            flight.failed(fail.kind, error.to_string());
            Err(fail)
        }
        Err(_) => {
            let fail = Fail::timeout_after(headers.as_millis() as u32);
            flight.failed(fail.kind, fail.to_string());
            Err(fail)
        }
    }
}

pub(crate) async fn send_api(
    cache: &Cache,
    hop: &Hop,
    role: Role,
    gap: &Gap,
    session: Option<&str>,
) -> Result<Response, String> {
    let (mut request, flight) =
        cache
            .net
            .tracer()
            .begin(cache.net.media_client(), Method::GET, hop, role, "audio");
    request = request.header(RANGE, range_header(gap));
    if let Some(session) = session {
        request = request.header("x-session-id", session);
    }
    match tokio::time::timeout(API_HEADERS_TIMEOUT, cache.net.pro().send(request, FOLLOW)).await {
        Ok(Ok(response)) => {
            flight.answered(response.status().as_u16(), 0);
            Ok(response)
        }
        Ok(Err(err)) => {
            flight.broke(&err);
            cache.net.edge().note_hop(hop, false);
            cache.net.relay_speed().failed(hop);
            Err(err.to_string())
        }
        Err(_) => {
            let fail = Fail::timeout_after(API_HEADERS_TIMEOUT.as_millis() as u32);
            flight.failed(fail.kind, fail.to_string());
            cache.net.edge().note_hop(hop, false);
            Err(fail.to_string())
        }
    }
}

pub(crate) async fn ask_progressive(net: &Net, url: &str, gap: &Gap) -> Result<Answer, Miss> {
    let sent = net
        .media_client()
        .get(url)
        .header(RANGE, range_header(gap))
        .send();
    let response = match tokio::time::timeout(API_HEADERS_TIMEOUT, sent).await {
        Ok(Ok(response)) => response,
        Ok(Err(err)) => return Err(Miss::Next(format!("request: {err}"))),
        Err(_) => return Err(Miss::Next("headers timeout".into())),
    };
    let status = response.status();
    if !status.is_success() {
        return Err(match http_failure(status, response).await {
            DownloadError::Fatal(err) => Miss::Stop(err),
            DownloadError::Retryable(err) => Miss::Next(err),
        });
    }
    parse_answer(response, gap, None, None)
}

pub(crate) fn parse_answer(
    response: Response,
    gap: &Gap,
    hop: Option<Hop>,
    quality: Option<PlaybackQuality>,
) -> Result<Answer, Miss> {
    if response.status() == StatusCode::PARTIAL_CONTENT {
        let raw = response
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .ok_or_else(|| Miss::Next("missing content-range".into()))?;
        let Some((start, end, total)) = content_range(raw) else {
            return Err(Miss::Next(format!("invalid content-range: {raw}")));
        };
        if start != gap.start {
            return Err(Miss::Next(format!(
                "range start {start} != requested {}",
                gap.start
            )));
        }
        if total < MIN_AUDIO_SIZE {
            return Err(Miss::Stop("Invalid audio data".into()));
        }
        return Ok(Answer {
            hop,
            response,
            start,
            expected_len: Some(end - start + 1),
            total: Some(total),
            supports_range: true,
            quality,
        });
    }
    if gap.start > 0 {
        return Err(Miss::Next("server returned 200 for non-zero range".into()));
    }
    let total = response.content_length().filter(|&len| len > 0);
    if let Some(len) = total
        && len < MIN_AUDIO_SIZE
    {
        return Err(Miss::Stop("Invalid audio data".into()));
    }
    Ok(Answer {
        hop,
        response,
        start: 0,
        expected_len: total,
        total,
        supports_range: false,
        quality,
    })
}

pub(crate) fn range_header(gap: &Gap) -> String {
    match gap.end {
        Some(end) if end > gap.start => format!("bytes={}-{}", gap.start, end - 1),
        _ => format!("bytes={}-", gap.start),
    }
}

pub(crate) fn content_range(value: &str) -> Option<(u64, u64, u64)> {
    let (span, total) = value.trim().strip_prefix("bytes ")?.split_once('/')?;
    let (start, end) = span.split_once('-')?;
    let start: u64 = start.parse().ok()?;
    let end: u64 = end.parse().ok()?;
    let total: u64 = total.parse().ok()?;
    (total > 0 && start <= end && end < total).then_some((start, end, total))
}

#[cfg(test)]
mod tests {
    use super::{Gap, content_range, range_header};

    #[test]
    fn range_headers_and_content_range_parse() {
        let closed = Gap {
            start: 0,
            end: Some(262_144),
            reader: 0,
        };
        let open = Gap {
            start: 100,
            end: None,
            reader: 0,
        };
        assert_eq!(range_header(&closed), "bytes=0-262143");
        assert_eq!(range_header(&open), "bytes=100-");
        assert_eq!(
            content_range("bytes 0-262143/2097152"),
            Some((0, 262_143, 2_097_152))
        );
        assert_eq!(content_range("bytes 20-10/100"), None);
        assert_eq!(content_range("bytes 10-100/100"), None);
        assert_eq!(content_range("bytes */100"), None);
    }
}
