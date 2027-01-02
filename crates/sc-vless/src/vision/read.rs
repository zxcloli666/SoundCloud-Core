use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, ReadBuf};

use crate::vision::{
    CMD_PADDING_CONTINUE, CMD_PADDING_DIRECT, CMD_PADDING_END, ReadNext, ReadPhase, VisionStream,
};

impl<S: AsyncRead + Unpin> AsyncRead for VisionStream<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        loop {
            if this.read_phase == ReadPhase::Direct {
                if !this.read_buf.is_empty() {
                    let n = this.read_buf.len().min(buf.remaining());
                    buf.put_slice(&this.read_buf[..n]);
                    this.read_buf.drain(..n);
                    return Poll::Ready(Ok(()));
                }
                return Pin::new(&mut this.io).poll_read(cx, buf);
            }

            if let Some(done) = step_unpad(this, buf)? {
                if done {
                    return Poll::Ready(Ok(()));
                }
                continue;
            }

            let mut tmp = [0u8; 4096];
            let mut rb = ReadBuf::new(&mut tmp);
            match Pin::new(&mut this.io).poll_read(cx, &mut rb) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(())) => {
                    if rb.filled().is_empty() {
                        return Poll::Ready(Ok(()));
                    }
                    this.read_buf.extend_from_slice(rb.filled());
                }
            }
        }
    }
}

fn step_unpad<S>(this: &mut VisionStream<S>, buf: &mut ReadBuf<'_>) -> io::Result<Option<bool>> {
    match this.read_phase {
        ReadPhase::NeedUuid => {
            if this.read_buf.len() < 16 {
                return Ok(None);
            }
            if this.read_buf[..16] != this.uuid {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "vision uuid mismatch",
                ));
            }
            this.read_buf.drain(..16);
            this.read_phase = ReadPhase::NeedHeader;
            Ok(Some(false))
        }
        ReadPhase::NeedHeader => {
            if this.read_buf.len() < 5 {
                return Ok(None);
            }
            let cmd = this.read_buf[0];
            let content_len = u16::from_be_bytes([this.read_buf[1], this.read_buf[2]]) as usize;
            let pad_len = u16::from_be_bytes([this.read_buf[3], this.read_buf[4]]) as usize;
            this.read_buf.drain(..5);
            let next = match cmd {
                CMD_PADDING_CONTINUE => ReadNext::Continue,
                CMD_PADDING_END | CMD_PADDING_DIRECT => ReadNext::Direct,
                _ => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "unknown vision command",
                    ));
                }
            };
            this.read_phase = next_phase_after_header(content_len, pad_len, next);
            Ok(Some(false))
        }
        ReadPhase::Content {
            remaining,
            pad,
            next,
        } => {
            if this.read_buf.is_empty() {
                return Ok(None);
            }
            let n = this.read_buf.len().min(remaining).min(buf.remaining());
            buf.put_slice(&this.read_buf[..n]);
            this.read_buf.drain(..n);
            let left = remaining - n;
            this.read_phase = if left > 0 {
                ReadPhase::Content {
                    remaining: left,
                    pad,
                    next,
                }
            } else {
                next_phase_after_content(pad, next)
            };
            Ok(Some(n > 0))
        }
        ReadPhase::SkipPadding { remaining, next } => {
            if this.read_buf.is_empty() {
                return Ok(None);
            }
            let n = this.read_buf.len().min(remaining);
            this.read_buf.drain(..n);
            let left = remaining - n;
            this.read_phase = if left > 0 {
                ReadPhase::SkipPadding {
                    remaining: left,
                    next,
                }
            } else {
                transition(next)
            };
            Ok(Some(false))
        }
        ReadPhase::Direct => Ok(Some(false)),
    }
}

fn next_phase_after_header(content_len: usize, pad_len: usize, next: ReadNext) -> ReadPhase {
    if content_len > 0 {
        ReadPhase::Content {
            remaining: content_len,
            pad: pad_len,
            next,
        }
    } else {
        next_phase_after_content(pad_len, next)
    }
}

fn next_phase_after_content(pad: usize, next: ReadNext) -> ReadPhase {
    if pad > 0 {
        ReadPhase::SkipPadding {
            remaining: pad,
            next,
        }
    } else {
        transition(next)
    }
}

fn transition(next: ReadNext) -> ReadPhase {
    match next {
        ReadNext::Continue => ReadPhase::NeedHeader,
        ReadNext::Direct => ReadPhase::Direct,
    }
}
