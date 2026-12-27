use bytes::{Bytes, BytesMut};
use futures_util::StreamExt;
use sc_net::wreq::{Client, Response};
use tokio::task::JoinHandle;
use url::Url;

pub(crate) const PREFETCH_SEGMENTS: usize = 3;

pub(crate) type Progress<'a> = &'a (dyn Fn(f64) + Send + Sync);

type Fetch = JoinHandle<Result<Bytes, String>>;

pub(crate) async fn download_progressive(
    client: &Client,
    url: &str,
    progress: Progress<'_>,
) -> Result<Bytes, String> {
    let response = send_ok(client, url).await?;
    let total = response.content_length().unwrap_or(0);
    let mut buf = BytesMut::with_capacity(total as usize);
    let mut body = response.bytes_stream();
    while let Some(chunk) = body.next().await {
        buf.extend_from_slice(&chunk.map_err(|error| format!("body: {error}"))?);
        if total > 0 {
            progress(buf.len() as f64 / total as f64);
        }
    }
    if buf.is_empty() {
        return Err("progressive download returned empty body".into());
    }
    Ok(buf.freeze())
}

pub(crate) async fn download_hls_full(
    client: &Client,
    m3u8_url: &str,
    progress: Progress<'_>,
) -> Result<Bytes, String> {
    let playlist = fetch_bytes(client, m3u8_url).await?;
    let (init_url, segments) = parse_m3u8(&String::from_utf8_lossy(&playlist), m3u8_url);
    if segments.is_empty() {
        return Err("No segments found in m3u8".into());
    }

    let mut buf = BytesMut::new();
    if let Some(init) = &init_url {
        let data = fetch_bytes(client, init).await?;
        if data.windows(4).any(|window| window == b"enca") {
            return Err("unsupported stream".into());
        }
        buf.extend_from_slice(&data);
    }

    let mut inflight: Vec<Fetch> = Vec::new();
    let mut next = 0usize;
    fill(&mut inflight, &mut next, client, &segments);
    let mut fetched = 0usize;
    while !inflight.is_empty() {
        match inflight.remove(0).await {
            Ok(Ok(chunk)) => {
                buf.extend_from_slice(&chunk);
                fetched += 1;
                progress(fetched as f64 / segments.len() as f64);
            }
            Ok(Err(error)) => return Err(format!("segment download: {error}")),
            Err(error) => return Err(format!("segment task panic: {error}")),
        }
        fill(&mut inflight, &mut next, client, &segments);
    }
    Ok(buf.freeze())
}

fn fill(inflight: &mut Vec<Fetch>, next: &mut usize, client: &Client, urls: &[String]) {
    while *next < urls.len() && inflight.len() < PREFETCH_SEGMENTS {
        let client = client.clone();
        let url = urls[*next].clone();
        inflight.push(tokio::spawn(
            async move { fetch_bytes(&client, &url).await },
        ));
        *next += 1;
    }
}

pub(crate) async fn fetch_bytes(client: &Client, url: &str) -> Result<Bytes, String> {
    let response = send_ok(client, url).await?;
    response
        .bytes()
        .await
        .map_err(|error| format!("body: {error}"))
}

async fn send_ok(client: &Client, url: &str) -> Result<Response, String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|error| format!("request: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("HTTP {status}"));
    }
    Ok(response)
}

pub(crate) fn parse_m3u8(content: &str, base_url: &str) -> (Option<String>, Vec<String>) {
    let base = Url::parse(base_url).ok();
    let mut init_url = None;
    let mut segments = Vec::new();
    for line in content.lines().map(str::trim) {
        if let Some(start) = line.find("#EXT-X-MAP:URI=\"") {
            let rest = &line[start + "#EXT-X-MAP:URI=\"".len()..];
            if let Some(end) = rest.find('"') {
                init_url = Some(resolve_url(&rest[..end], base.as_ref()));
            }
            continue;
        }
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        segments.push(resolve_url(line, base.as_ref()));
    }
    (init_url, segments)
}

fn resolve_url(url: &str, base: Option<&Url>) -> String {
    if url.starts_with("http://") || url.starts_with("https://") {
        return url.to_string();
    }
    base.and_then(|base| base.join(url).ok())
        .map_or_else(|| url.to_string(), String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_playlist_gives_its_init_and_segments_resolved_against_the_manifest() {
        let playlist = "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:10,\nseg1.m4s\n\n#EXTINF:10,\nhttps://cdn.test/abs/seg2.m4s\n#EXT-X-ENDLIST\n";
        let (init, segments) = parse_m3u8(playlist, "https://cf.test/a/b/index.m3u8");
        assert_eq!(init.as_deref(), Some("https://cf.test/a/b/init.mp4"));
        assert_eq!(
            segments,
            [
                "https://cf.test/a/b/seg1.m4s",
                "https://cdn.test/abs/seg2.m4s"
            ]
        );
    }

    #[test]
    fn a_playlist_without_segments_is_empty() {
        let (init, segments) = parse_m3u8("#EXTM3U\n#EXT-X-ENDLIST\n", "https://x.test/p.m3u8");
        assert_eq!(init, None);
        assert!(segments.is_empty());
    }
}
