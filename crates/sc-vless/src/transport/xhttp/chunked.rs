use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChunkReadState {
    SizeLine,
    Data(usize),
    DataCrLf(usize),
    Done,
}

pub struct ChunkedStream<S> {
    io: S,
    raw_in: Vec<u8>,
    state: ChunkReadState,
    wire_out: Vec<u8>,
    wire_pos: usize,
    sent_eof: bool,
}

impl<S> ChunkedStream<S> {
    pub fn new(io: S, initial_in: Vec<u8>) -> Self {
        Self {
            io,
            raw_in: initial_in,
            state: ChunkReadState::SizeLine,
            wire_out: Vec::new(),
            wire_pos: 0,
            sent_eof: false,
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for ChunkedStream<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        loop {
            match this.state {
                ChunkReadState::Done => return Poll::Ready(Ok(())),
                ChunkReadState::SizeLine => {
                    if let Some(crlf) = find_crlf(&this.raw_in) {
                        let line = std::str::from_utf8(&this.raw_in[..crlf])
                            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad chunk size"))?;
                        let hex_part = line.split(';').next().unwrap_or("").trim();
                        let size = usize::from_str_radix(hex_part, 16).map_err(|_| {
                            io::Error::new(io::ErrorKind::InvalidData, "invalid chunk hex")
                        })?;
                        this.raw_in.drain(..crlf + 2);
                        this.state = if size == 0 {
                            ChunkReadState::Done
                        } else {
                            ChunkReadState::Data(size)
                        };
                        continue;
                    }
                }
                ChunkReadState::Data(rem) => {
                    if !this.raw_in.is_empty() {
                        let n = this.raw_in.len().min(rem).min(buf.remaining());
                        buf.put_slice(&this.raw_in[..n]);
                        this.raw_in.drain(..n);
                        this.state = if rem - n == 0 {
                            ChunkReadState::DataCrLf(2)
                        } else {
                            ChunkReadState::Data(rem - n)
                        };
                        return Poll::Ready(Ok(()));
                    }
                }
                ChunkReadState::DataCrLf(rem) => {
                    if this.raw_in.len() >= rem {
                        this.raw_in.drain(..rem);
                        this.state = ChunkReadState::SizeLine;
                        continue;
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
                        this.state = ChunkReadState::Done;
                        return Poll::Ready(Ok(()));
                    }
                    this.raw_in.extend_from_slice(rb.filled());
                }
            }
        }
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for ChunkedStream<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        if drain_out(this, cx)?.is_pending() {
            return Poll::Pending;
        }
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        let header = format!("{:x}\r\n", buf.len());
        let mut frame = Vec::with_capacity(header.len() + buf.len() + 2);
        frame.extend_from_slice(header.as_bytes());
        frame.extend_from_slice(buf);
        frame.extend_from_slice(b"\r\n");
        this.wire_out = frame;
        let _ = drain_out(this, cx);
        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if drain_out(this, cx)?.is_pending() {
            return Poll::Pending;
        }
        Pin::new(&mut this.io).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if drain_out(this, cx)?.is_pending() {
            return Poll::Pending;
        }
        if !this.sent_eof {
            this.sent_eof = true;
            this.wire_out = b"0\r\n\r\n".to_vec();
            if drain_out(this, cx)?.is_pending() {
                return Poll::Pending;
            }
        }
        Pin::new(&mut this.io).poll_shutdown(cx)
    }
}

fn drain_out<S: AsyncWrite + Unpin>(
    this: &mut ChunkedStream<S>,
    cx: &mut Context<'_>,
) -> Poll<io::Result<()>> {
    while this.wire_pos < this.wire_out.len() {
        match Pin::new(&mut this.io).poll_write(cx, &this.wire_out[this.wire_pos..]) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
            Poll::Ready(Ok(0)) => {
                return Poll::Ready(Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "chunked write zero",
                )));
            }
            Poll::Ready(Ok(n)) => this.wire_pos += n,
        }
    }
    this.wire_out.clear();
    this.wire_pos = 0;
    Poll::Ready(Ok(()))
}

fn find_crlf(buf: &[u8]) -> Option<usize> {
    buf.windows(2).position(|w| w == b"\r\n")
}
