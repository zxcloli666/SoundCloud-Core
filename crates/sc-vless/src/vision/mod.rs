mod read;

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::AsyncWrite;

pub(crate) const CMD_PADDING_CONTINUE: u8 = 0x00;
pub(crate) const CMD_PADDING_END: u8 = 0x01;
pub(crate) const CMD_PADDING_DIRECT: u8 = 0x02;
const MAX_VISION_BLOCK: usize = 8192;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadPhase {
    NeedUuid,
    NeedHeader,
    Content {
        remaining: usize,
        pad: usize,
        next: ReadNext,
    },
    SkipPadding {
        remaining: usize,
        next: ReadNext,
    },
    Direct,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadNext {
    Continue,
    Direct,
}

pub struct VisionStream<S> {
    pub(crate) io: S,
    pub(crate) uuid: [u8; 16],
    pub(crate) read_phase: ReadPhase,
    pub(crate) read_buf: Vec<u8>,
    write_direct: bool,
    write_sent_uuid: bool,
    write_tls_seen: bool,
    write_packets: u8,
    wire_out: Vec<u8>,
    wire_pos: usize,
}

impl<S> VisionStream<S> {
    pub fn new(io: S, uuid: [u8; 16]) -> Self {
        Self {
            io,
            uuid,
            read_phase: ReadPhase::NeedUuid,
            read_buf: Vec::with_capacity(4096),
            write_direct: false,
            write_sent_uuid: false,
            write_tls_seen: false,
            write_packets: 0,
            wire_out: Vec::new(),
            wire_pos: 0,
        }
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for VisionStream<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        if drain_vision_out(this, cx)?.is_pending() {
            return Poll::Pending;
        }
        if this.write_direct {
            return Pin::new(&mut this.io).poll_write(cx, buf);
        }
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }

        let chunk_len = buf.len().min(MAX_VISION_BLOCK);
        let chunk = &buf[..chunk_len];
        let cmd = choose_write_command(this, chunk);
        let pad_len = pick_padding_len(chunk_len);

        let mut frame = Vec::with_capacity(16 + 5 + chunk_len + pad_len);
        if !this.write_sent_uuid {
            frame.extend_from_slice(&this.uuid);
            this.write_sent_uuid = true;
        }
        frame.push(cmd);
        frame.extend_from_slice(&(chunk_len as u16).to_be_bytes());
        frame.extend_from_slice(&(pad_len as u16).to_be_bytes());
        frame.extend_from_slice(chunk);
        if pad_len > 0 {
            let start = frame.len();
            frame.resize(start + pad_len, 0);
            let _ = getrandom::fill(&mut frame[start..]);
        }

        if cmd == CMD_PADDING_DIRECT || cmd == CMD_PADDING_END {
            this.write_direct = true;
        }
        this.wire_out = frame;
        let _ = drain_vision_out(this, cx);
        Poll::Ready(Ok(chunk_len))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if drain_vision_out(this, cx)?.is_pending() {
            return Poll::Pending;
        }
        Pin::new(&mut this.io).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if drain_vision_out(this, cx)?.is_pending() {
            return Poll::Pending;
        }
        Pin::new(&mut this.io).poll_shutdown(cx)
    }
}

fn choose_write_command<S>(this: &mut VisionStream<S>, chunk: &[u8]) -> u8 {
    this.write_packets = this.write_packets.saturating_add(1);
    let is_tls_hs = chunk.len() >= 3 && chunk[0] == 0x16 && chunk[1] == 0x03;
    let is_tls_app = chunk.len() >= 3 && chunk[0] == 0x17 && chunk[1] == 0x03 && chunk[2] == 0x03;
    if is_tls_hs {
        this.write_tls_seen = true;
        return CMD_PADDING_CONTINUE;
    }
    if is_tls_app && this.write_tls_seen {
        return CMD_PADDING_DIRECT;
    }
    if this.write_tls_seen && this.write_packets < 5 {
        return CMD_PADDING_CONTINUE;
    }
    CMD_PADDING_END
}

fn pick_padding_len(content_len: usize) -> usize {
    let mut b = [0u8; 2];
    let _ = getrandom::fill(&mut b);
    let r = u16::from_be_bytes(b) as usize;
    if content_len < 900 {
        64 + (r % 256)
    } else {
        16 + (r % 64)
    }
}

fn drain_vision_out<S: AsyncWrite + Unpin>(
    this: &mut VisionStream<S>,
    cx: &mut Context<'_>,
) -> Poll<io::Result<()>> {
    while this.wire_pos < this.wire_out.len() {
        match Pin::new(&mut this.io).poll_write(cx, &this.wire_out[this.wire_pos..]) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
            Poll::Ready(Ok(0)) => {
                return Poll::Ready(Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "vision write zero",
                )));
            }
            Poll::Ready(Ok(n)) => this.wire_pos += n,
        }
    }
    this.wire_out.clear();
    this.wire_pos = 0;
    Poll::Ready(Ok(()))
}
