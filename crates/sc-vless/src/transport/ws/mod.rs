mod frame;

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, ReadBuf};

use crate::error::VlessError;
use crate::transport::httpupgrade::read_http_head;
use crate::transport::ws::frame::{
    MAX_WS_FRAME, WsDecoded, compute_ws_accept, decode_ws_frame, encode_ws_binary,
};

pub async fn connect_ws<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    host: &str,
    path: &str,
) -> Result<WsStream<S>, VlessError> {
    let mut key_bytes = [0u8; 16];
    getrandom::fill(&mut key_bytes).map_err(|e| VlessError::Crypto(e.to_string()))?;
    let key_b64 = STANDARD.encode(key_bytes);
    let expected_accept = compute_ws_accept(&key_b64);

    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key_b64}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await?;
    stream.flush().await?;

    let (head, leftover) = read_http_head(&mut stream).await?;
    let mut headers = [httparse::EMPTY_HEADER; 32];
    let mut resp = httparse::Response::new(&mut headers);
    match resp.parse(&head) {
        Ok(httparse::Status::Complete(_)) if resp.code == Some(101) => {
            let accept_ok = resp.headers.iter().any(|h| {
                h.name.eq_ignore_ascii_case("sec-websocket-accept")
                    && std::str::from_utf8(h.value).ok().map(str::trim) == Some(&expected_accept)
            });
            if !accept_ok {
                return Err(VlessError::Transport("bad sec-websocket-accept".into()));
            }
            Ok(WsStream::new(stream, true, leftover))
        }
        _ => Err(VlessError::Transport("websocket upgrade failed".into())),
    }
}

pub async fn accept_ws<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    expected_path: &str,
) -> Result<WsStream<S>, VlessError> {
    let (head, leftover) = read_http_head(&mut stream).await?;
    let mut headers = [httparse::EMPTY_HEADER; 32];
    let mut req = httparse::Request::new(&mut headers);
    let Ok(httparse::Status::Complete(_)) = req.parse(&head) else {
        return Err(VlessError::Transport("invalid ws request".into()));
    };
    let path = req.path.unwrap_or("/");
    if path != expected_path {
        let _ = stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
            .await;
        return Err(VlessError::Transport(format!("ws path mismatch: {path}")));
    }
    let ws_key = req
        .headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case("sec-websocket-key"))
        .and_then(|h| std::str::from_utf8(h.value).ok())
        .map(str::trim)
        .ok_or_else(|| VlessError::Transport("missing sec-websocket-key".into()))?;
    let accept = compute_ws_accept(ws_key);
    let resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    stream.write_all(resp.as_bytes()).await?;
    stream.flush().await?;
    Ok(WsStream::new(stream, false, leftover))
}

pub struct WsStream<S> {
    io: S,
    is_client: bool,
    raw_in: Vec<u8>,
    plain_in: Vec<u8>,
    plain_pos: usize,
    wire_out: Vec<u8>,
    wire_pos: usize,
    eof: bool,
}

impl<S> WsStream<S> {
    fn new(io: S, is_client: bool, initial_in: Vec<u8>) -> Self {
        Self {
            io,
            is_client,
            raw_in: initial_in,
            plain_in: Vec::new(),
            plain_pos: 0,
            wire_out: Vec::new(),
            wire_pos: 0,
            eof: false,
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for WsStream<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        loop {
            if this.plain_pos < this.plain_in.len() {
                let avail = &this.plain_in[this.plain_pos..];
                let n = avail.len().min(buf.remaining());
                buf.put_slice(&avail[..n]);
                this.plain_pos += n;
                if this.plain_pos == this.plain_in.len() {
                    this.plain_in.clear();
                    this.plain_pos = 0;
                }
                return Poll::Ready(Ok(()));
            }
            if this.eof {
                return Poll::Ready(Ok(()));
            }
            if let Some(frame) = decode_ws_frame(&mut this.raw_in) {
                match frame {
                    WsDecoded::Data(payload) => {
                        this.plain_in = payload;
                        this.plain_pos = 0;
                        continue;
                    }
                    WsDecoded::Control => continue,
                    WsDecoded::Close => {
                        this.eof = true;
                        return Poll::Ready(Ok(()));
                    }
                }
            }
            let mut tmp = [0u8; 8192];
            let mut rb = ReadBuf::new(&mut tmp);
            match Pin::new(&mut this.io).poll_read(cx, &mut rb) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(())) => {
                    if rb.filled().is_empty() {
                        this.eof = true;
                        return Poll::Ready(Ok(()));
                    }
                    this.raw_in.extend_from_slice(rb.filled());
                }
            }
        }
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for WsStream<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        if drain_ws_out(this, cx)?.is_pending() {
            return Poll::Pending;
        }
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        let chunk_len = buf.len().min(MAX_WS_FRAME);
        this.wire_out = encode_ws_binary(&buf[..chunk_len], this.is_client);
        let _ = drain_ws_out(this, cx);
        Poll::Ready(Ok(chunk_len))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if drain_ws_out(this, cx)?.is_pending() {
            return Poll::Pending;
        }
        Pin::new(&mut this.io).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if drain_ws_out(this, cx)?.is_pending() {
            return Poll::Pending;
        }
        Pin::new(&mut this.io).poll_shutdown(cx)
    }
}

fn drain_ws_out<S: AsyncWrite + Unpin>(
    this: &mut WsStream<S>,
    cx: &mut Context<'_>,
) -> Poll<io::Result<()>> {
    while this.wire_pos < this.wire_out.len() {
        match Pin::new(&mut this.io).poll_write(cx, &this.wire_out[this.wire_pos..]) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
            Poll::Ready(Ok(0)) => {
                return Poll::Ready(Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "ws write zero",
                )));
            }
            Poll::Ready(Ok(n)) => this.wire_pos += n,
        }
    }
    this.wire_out.clear();
    this.wire_pos = 0;
    Poll::Ready(Ok(()))
}
