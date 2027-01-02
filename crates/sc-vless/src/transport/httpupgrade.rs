use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::error::VlessError;
use crate::transport::PrefixedStream;

const MAX_HEADER_BYTES: usize = 8192;

pub async fn connect_httpupgrade<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    host: &str,
    path: &str,
) -> Result<PrefixedStream<S>, VlessError> {
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await?;
    stream.flush().await?;

    let (header_bytes, leftover) = read_http_head(&mut stream).await?;
    let mut headers = [httparse::EMPTY_HEADER; 32];
    let mut resp = httparse::Response::new(&mut headers);
    match resp.parse(&header_bytes) {
        Ok(httparse::Status::Complete(_)) if resp.code == Some(101) => {
            Ok(PrefixedStream::new(leftover, stream))
        }
        Ok(httparse::Status::Complete(_)) => Err(VlessError::Transport(format!(
            "httpupgrade rejected with status {:?}",
            resp.code
        ))),
        _ => Err(VlessError::Transport("invalid httpupgrade response".into())),
    }
}

pub async fn accept_httpupgrade<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    expected_path: &str,
) -> Result<PrefixedStream<S>, VlessError> {
    let (header_bytes, leftover) = read_http_head(&mut stream).await?;
    let mut headers = [httparse::EMPTY_HEADER; 32];
    let mut req = httparse::Request::new(&mut headers);
    match req.parse(&header_bytes) {
        Ok(httparse::Status::Complete(_)) => {
            let path = req.path.unwrap_or("/");
            if path != expected_path {
                let _ = stream
                    .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                    .await;
                return Err(VlessError::Transport(format!(
                    "httpupgrade path mismatch: {path}"
                )));
            }
            let has_upgrade = req.headers.iter().any(|h| {
                h.name.eq_ignore_ascii_case("upgrade")
                    && h.value.eq_ignore_ascii_case(b"websocket")
            });
            if !has_upgrade {
                return Err(VlessError::Transport("missing upgrade header".into()));
            }
            stream
                .write_all(
                    b"HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n",
                )
                .await?;
            stream.flush().await?;
            Ok(PrefixedStream::new(leftover, stream))
        }
        _ => Err(VlessError::Transport("invalid httpupgrade request".into())),
    }
}

pub(crate) async fn read_http_head<S: AsyncRead + Unpin>(
    stream: &mut S,
) -> Result<(Vec<u8>, Vec<u8>), VlessError> {
    let mut buf = Vec::with_capacity(512);
    let mut tmp = [0u8; 512];
    loop {
        if let Some(pos) = find_header_end(&buf) {
            let leftover = buf.split_off(pos);
            return Ok((buf, leftover));
        }
        if buf.len() >= MAX_HEADER_BYTES {
            return Err(VlessError::Transport("http headers exceed limit".into()));
        }
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            return Err(VlessError::Transport("eof while reading http headers".into()));
        }
        buf.extend_from_slice(&tmp[..n]);
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| i + 4)
}
