#![allow(dead_code)]

pub mod crypto;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use futures_util::future::BoxFuture;
use sc_stream::{FetchedChunk, SegmentFetcher, StreamError};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use url::Url;

pub struct Route {
    pub body: Vec<u8>,
    pub delay: Duration,
}

pub type RequestLog = Arc<Mutex<Vec<(String, Option<String>)>>>;

pub struct TestServer {
    pub addr: SocketAddr,
    pub requests: RequestLog,
    _handle: tokio::task::JoinHandle<()>,
}

impl TestServer {
    pub async fn start(routes: HashMap<String, Route>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let routes = Arc::new(routes);
        let requests = Arc::new(Mutex::new(Vec::new()));
        let reqs_bg = Arc::clone(&requests);

        let handle = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let routes = Arc::clone(&routes);
                let reqs = Arc::clone(&reqs_bg);
                tokio::spawn(async move {
                    handle_conn(&mut sock, &routes, &reqs).await;
                });
            }
        });

        Self {
            addr,
            requests,
            _handle: handle,
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.addr, path)
    }
}

async fn handle_conn(
    sock: &mut TcpStream,
    routes: &HashMap<String, Route>,
    reqs: &Mutex<Vec<(String, Option<String>)>>,
) {
    let mut buf = vec![0u8; 8192];
    let n = match sock.read(&mut buf).await {
        Ok(n) if n > 0 => n,
        _ => return,
    };
    let req = String::from_utf8_lossy(&buf[..n]);
    let mut lines = req.lines();
    let first = lines.next().unwrap_or("");
    let path = first.split_whitespace().nth(1).unwrap_or("/").to_owned();
    let range_hdr = lines.find_map(|line| {
        let (k, v) = line.split_once(':')?;
        k.eq_ignore_ascii_case("range").then(|| v.trim().to_owned())
    });
    reqs.lock().unwrap().push((path.clone(), range_hdr.clone()));

    let Some(route) = routes.get(&path) else {
        let _ = sock
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await;
        return;
    };
    if !route.delay.is_zero() {
        tokio::time::sleep(route.delay).await;
    }

    let total = route.body.len();
    if let Some(hdr) = range_hdr.as_deref().and_then(|h| h.strip_prefix("bytes=")) {
        let (s_str, e_str) = hdr.split_once('-').unwrap_or(("0", ""));
        let start = s_str.parse::<usize>().unwrap_or(0).min(total);
        let end = e_str
            .parse::<usize>()
            .ok()
            .map_or(total.saturating_sub(1), |e| e.min(total.saturating_sub(1)));
        let slice = if start <= end && start < total {
            &route.body[start..=end]
        } else {
            &[]
        };
        let header = format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",
            slice.len(),
            start,
            start + slice.len().saturating_sub(1),
            total
        );
        let _ = sock.write_all(header.as_bytes()).await;
        let _ = sock.write_all(slice).await;
    } else {
        let header =
            format!("HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n");
        let _ = sock.write_all(header.as_bytes()).await;
        let _ = sock.write_all(&route.body).await;
    }
}

pub struct TcpHttpFetcher;

impl SegmentFetcher for TcpHttpFetcher {
    fn fetch(
        &self,
        url: &str,
        range: Option<(u64, Option<u64>)>,
    ) -> BoxFuture<'static, Result<FetchedChunk, StreamError>> {
        let url_owned = url.to_owned();
        Box::pin(async move {
            let parsed =
                Url::parse(&url_owned).map_err(|e| StreamError::Transport(e.to_string()))?;
            let host = parsed
                .host_str()
                .ok_or_else(|| StreamError::Transport("missing host".into()))?;
            let port = parsed.port_or_known_default().unwrap_or(80);
            let mut stream = TcpStream::connect((host, port)).await?;
            let path = parsed.path();
            let mut req = format!("GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\n");
            if let Some((start, end)) = range {
                match end {
                    Some(e) => req.push_str(&format!("Range: bytes={start}-{e}\r\n")),
                    None => req.push_str(&format!("Range: bytes={start}-\r\n")),
                }
            }
            req.push_str("Connection: close\r\n\r\n");
            stream.write_all(req.as_bytes()).await?;

            let mut raw = Vec::new();
            stream.read_to_end(&mut raw).await?;
            let split = raw
                .windows(4)
                .position(|w| w == b"\r\n\r\n")
                .ok_or_else(|| StreamError::Transport("malformed HTTP response".into()))?;
            let head = String::from_utf8_lossy(&raw[..split]);
            let body = Bytes::copy_from_slice(&raw[split + 4..]);

            let status = head
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(500);
            if status != 200 && status != 206 {
                return Err(StreamError::Http {
                    status,
                    url: url_owned,
                });
            }
            if status == 206 {
                let (start, total) = parse_content_range(&head);
                Ok(FetchedChunk::partial(body, start, total))
            } else {
                Ok(FetchedChunk::full(body))
            }
        })
    }
}

fn parse_content_range(head: &str) -> (u64, Option<u64>) {
    for line in head.lines() {
        if let Some((k, v)) = line.split_once(':')
            && k.eq_ignore_ascii_case("content-range")
            && let Some(rest) = v.trim().strip_prefix("bytes ")
            && let Some((span, total_str)) = rest.split_once('/')
        {
            let start = span
                .split_once('-')
                .and_then(|(s, _)| s.parse::<u64>().ok())
                .unwrap_or(0);
            let total = total_str.parse::<u64>().ok();
            return (start, total);
        }
    }
    (0, None)
}
