use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::error::VlessError;
use crate::transport::httpupgrade::read_http_head;
use crate::transport::xhttp::chunked::ChunkedStream;
use crate::transport::xhttp::hub::{SplitChannelStream, XhttpSessionHub};
use crate::transport::{AsyncIo, BoxStream};

const CHUNKED_200: &[u8] = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nCache-Control: no-store\r\nContent-Type: application/octet-stream\r\n\r\n";
const EMPTY_200: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: keep-alive\r\n\r\n";

pub enum XhttpAcceptOutcome {
    Session(BoxStream),
    UpstreamHandled,
}

pub async fn accept_xhttp<S: AsyncIo + 'static>(
    mut stream: S,
    base_path: &str,
    hub: XhttpSessionHub,
) -> Result<XhttpAcceptOutcome, VlessError> {
    let (head, leftover) = read_http_head(&mut stream).await?;
    let (method, path, content_len) = parse_request_head(&head)?;
    let norm_base = base_path.trim_end_matches('/');
    let norm_path = path.split('?').next().unwrap_or(&path);

    if method == "POST" && norm_path.trim_end_matches('/') == norm_base {
        stream.write_all(CHUNKED_200).await?;
        stream.flush().await?;
        return Ok(XhttpAcceptOutcome::Session(Box::new(ChunkedStream::new(
            stream, leftover,
        ))));
    }

    let suffix = norm_path
        .strip_prefix(norm_base)
        .and_then(|s| s.strip_prefix('/'))
        .ok_or_else(|| VlessError::Transport(format!("xhttp path mismatch: {path}")))?;
    let parts: Vec<&str> = suffix.split('/').filter(|s| !s.is_empty()).collect();

    match (method.as_str(), parts.as_slice()) {
        ("GET", [sid]) => {
            let rx = hub.take_downstream_rx(sid)?;
            stream.write_all(CHUNKED_200).await?;
            stream.flush().await?;
            let writer = ChunkedStream::new(stream, Vec::new());
            let split = SplitChannelStream::new(rx, writer, hub, (*sid).to_owned());
            Ok(XhttpAcceptOutcome::Session(Box::new(split)))
        }
        ("POST", [sid]) => {
            let tx = hub.upstream_tx(sid);
            let mut reader = ChunkedStream::new(stream, leftover);
            let mut buf = [0u8; 8192];
            loop {
                let n = reader.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                if tx.send(buf[..n].to_vec()).await.is_err() {
                    break;
                }
            }
            Ok(XhttpAcceptOutcome::UpstreamHandled)
        }
        ("POST", [sid, seq_str]) => {
            let seq = seq_str
                .parse::<u64>()
                .map_err(|_| VlessError::Transport("invalid xhttp packet seq".into()))?;
            handle_packet_up_loop(stream, leftover, norm_base, sid, seq, content_len, hub).await?;
            Ok(XhttpAcceptOutcome::UpstreamHandled)
        }
        _ => Err(VlessError::Transport(format!(
            "unsupported xhttp request: {method} {path}"
        ))),
    }
}

async fn handle_packet_up_loop<S: AsyncIo>(
    mut stream: S,
    mut leftover: Vec<u8>,
    norm_base: &str,
    first_sid: &str,
    first_seq: u64,
    first_len: usize,
    hub: XhttpSessionHub,
) -> Result<(), VlessError> {
    let mut sid = first_sid.to_owned();
    let mut seq = first_seq;
    let mut content_len = first_len;

    loop {
        let body = read_exact_body(&mut stream, &mut leftover, content_len).await?;
        hub.push_packet(&sid, seq, body).await?;
        stream.write_all(EMPTY_200).await?;
        stream.flush().await?;

        let next_head = read_next_head_with_leftover(&mut stream, &mut leftover).await?;
        let Some(head) = next_head else {
            return Ok(());
        };
        let (method, path, clen) = parse_request_head(&head)?;
        if method != "POST" {
            return Ok(());
        }
        let norm_path = path.split('?').next().unwrap_or(&path);
        let Some(suffix) = norm_path
            .strip_prefix(norm_base)
            .and_then(|s| s.strip_prefix('/'))
        else {
            return Ok(());
        };
        let parts: Vec<&str> = suffix.split('/').filter(|s| !s.is_empty()).collect();
        let [next_sid, next_seq_str] = parts.as_slice() else {
            return Ok(());
        };
        sid = (*next_sid).to_owned();
        seq = next_seq_str
            .parse::<u64>()
            .map_err(|_| VlessError::Transport("invalid packet seq".into()))?;
        content_len = clen;
    }
}

async fn read_exact_body<S: AsyncIo>(
    stream: &mut S,
    leftover: &mut Vec<u8>,
    len: usize,
) -> Result<Vec<u8>, VlessError> {
    while leftover.len() < len {
        let mut tmp = [0u8; 4096];
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            return Err(VlessError::Transport("eof reading xhttp packet body".into()));
        }
        leftover.extend_from_slice(&tmp[..n]);
    }
    Ok(leftover.drain(..len).collect())
}

async fn read_next_head_with_leftover<S: AsyncIo>(
    stream: &mut S,
    leftover: &mut Vec<u8>,
) -> Result<Option<Vec<u8>>, VlessError> {
    let mut tmp = [0u8; 512];
    loop {
        if let Some(pos) = leftover.windows(4).position(|w| w == b"\r\n\r\n") {
            let head: Vec<u8> = leftover.drain(..pos + 4).collect();
            return Ok(Some(head));
        }
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            return Ok(None);
        }
        leftover.extend_from_slice(&tmp[..n]);
    }
}

fn parse_request_head(head: &[u8]) -> Result<(String, String, usize), VlessError> {
    let mut headers = [httparse::EMPTY_HEADER; 32];
    let mut req = httparse::Request::new(&mut headers);
    let Ok(httparse::Status::Complete(_)) = req.parse(head) else {
        return Err(VlessError::Transport("invalid xhttp request".into()));
    };
    let method = req
        .method
        .ok_or_else(|| VlessError::Transport("missing http method".into()))?
        .to_owned();
    let path = req
        .path
        .ok_or_else(|| VlessError::Transport("missing http path".into()))?
        .to_owned();
    let content_len = req
        .headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case("content-length"))
        .and_then(|h| std::str::from_utf8(h.value).ok())
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(0);
    Ok((method, path, content_len))
}
