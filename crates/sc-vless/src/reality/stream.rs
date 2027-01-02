use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use crate::reality::record::{MAX_CIPHERTEXT_RECORD, MAX_PLAINTEXT_CHUNK, Tls13RecordCipher};

pub struct RealityStream<S> {
    io: S,
    read_cipher: Tls13RecordCipher,
    write_cipher: Tls13RecordCipher,
    raw_in: Vec<u8>,
    plain_in: Vec<u8>,
    plain_pos: usize,
    wire_out: Vec<u8>,
    wire_pos: usize,
    eof: bool,
}

impl<S> RealityStream<S> {
    pub fn new(io: S, read_cipher: Tls13RecordCipher, write_cipher: Tls13RecordCipher) -> Self {
        Self {
            io,
            read_cipher,
            write_cipher,
            raw_in: Vec::with_capacity(4096),
            plain_in: Vec::new(),
            plain_pos: 0,
            wire_out: Vec::new(),
            wire_pos: 0,
            eof: false,
        }
    }

    pub fn into_inner(self) -> S {
        self.io
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for RealityStream<S> {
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
            if let Some(res) = try_decode_next_record(this) {
                match res {
                    Ok(true) => continue,
                    Ok(false) => return Poll::Ready(Ok(())),
                    Err(e) => return Poll::Ready(Err(e)),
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

fn try_decode_next_record<S>(this: &mut RealityStream<S>) -> Option<io::Result<bool>> {
    if this.raw_in.len() < 5 {
        return None;
    }
    let header: [u8; 5] = this.raw_in[..5].try_into().ok()?;
    let rec_len = u16::from_be_bytes([header[3], header[4]]) as usize;
    if rec_len > MAX_CIPHERTEXT_RECORD {
        return Some(Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "tls record too large",
        )));
    }
    if this.raw_in.len() < 5 + rec_len {
        return None;
    }
    let body: Vec<u8> = this.raw_in.drain(..5 + rec_len).skip(5).collect();
    if header[0] == 0x14 {
        return Some(Ok(true));
    }
    if header[0] != 0x17 {
        return Some(Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unexpected tls record type",
        )));
    }
    match this.read_cipher.decrypt_record(&header, &body) {
        Ok((0x17, plain)) => {
            this.plain_in = plain;
            this.plain_pos = 0;
            Some(Ok(true))
        }
        Ok((0x16, _)) => Some(Ok(true)),
        Ok((0x15, alert)) => {
            if alert.get(1) == Some(&0) {
                this.eof = true;
                Some(Ok(false))
            } else {
                Some(Err(io::Error::new(
                    io::ErrorKind::ConnectionReset,
                    "tls alert received",
                )))
            }
        }
        Ok(_) => Some(Ok(true)),
        Err(e) => Some(Err(io::Error::new(io::ErrorKind::InvalidData, e.to_string()))),
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for RealityStream<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        if drain_wire(this, cx)?.is_pending() {
            return Poll::Pending;
        }
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        let chunk_len = buf.len().min(MAX_PLAINTEXT_CHUNK);
        match this.write_cipher.encrypt_record(0x17, &buf[..chunk_len]) {
            Ok(rec) => {
                this.wire_out = rec;
                let _ = drain_wire(this, cx);
                Poll::Ready(Ok(chunk_len))
            }
            Err(e) => Poll::Ready(Err(io::Error::other(e.to_string()))),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if drain_wire(this, cx)?.is_pending() {
            return Poll::Pending;
        }
        Pin::new(&mut this.io).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if drain_wire(this, cx)?.is_pending() {
            return Poll::Pending;
        }
        Pin::new(&mut this.io).poll_shutdown(cx)
    }
}

fn drain_wire<S: AsyncWrite + Unpin>(
    this: &mut RealityStream<S>,
    cx: &mut Context<'_>,
) -> Poll<io::Result<()>> {
    while this.wire_pos < this.wire_out.len() {
        match Pin::new(&mut this.io).poll_write(cx, &this.wire_out[this.wire_pos..]) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
            Poll::Ready(Ok(0)) => {
                return Poll::Ready(Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "write zero",
                )));
            }
            Poll::Ready(Ok(n)) => this.wire_pos += n,
        }
    }
    this.wire_out.clear();
    this.wire_pos = 0;
    Poll::Ready(Ok(()))
}
