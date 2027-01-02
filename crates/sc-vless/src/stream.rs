use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use crate::transport::{AsyncIo, BoxStream};
#[cfg(feature = "client")]
use crate::wire::VLESS_VERSION;

pub struct VlessStream {
    inner: BoxStream,
}

impl VlessStream {
    pub fn new<S: AsyncIo + 'static>(stream: S) -> Self {
        Self {
            inner: Box::new(stream),
        }
    }

    pub fn from_boxed(inner: BoxStream) -> Self {
        Self { inner }
    }
}

impl AsyncRead for VlessStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for VlessStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

#[cfg(feature = "client")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum RespPhase {
    Header,
    Addons(usize),
    Ready,
}

#[cfg(feature = "client")]
pub(crate) struct VlessClientResponseStripper<S> {
    io: S,
    phase: RespPhase,
    buf: Vec<u8>,
}

#[cfg(feature = "client")]
impl<S> VlessClientResponseStripper<S> {
    pub(crate) fn new(io: S) -> Self {
        Self {
            io,
            phase: RespPhase::Header,
            buf: Vec::new(),
        }
    }
}

#[cfg(feature = "client")]
impl<S: AsyncRead + Unpin> AsyncRead for VlessClientResponseStripper<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        loop {
            if this.phase == RespPhase::Ready {
                if !this.buf.is_empty() {
                    let n = this.buf.len().min(buf.remaining());
                    buf.put_slice(&this.buf[..n]);
                    this.buf.drain(..n);
                    return Poll::Ready(Ok(()));
                }
                return Pin::new(&mut this.io).poll_read(cx, buf);
            }

            match this.phase {
                RespPhase::Header if this.buf.len() >= 2 => {
                    if this.buf[0] != VLESS_VERSION {
                        return Poll::Ready(Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "bad vless response version",
                        )));
                    }
                    let addons_len = this.buf[1] as usize;
                    this.buf.drain(..2);
                    this.phase = if addons_len == 0 {
                        RespPhase::Ready
                    } else {
                        RespPhase::Addons(addons_len)
                    };
                    continue;
                }
                RespPhase::Addons(rem) if !this.buf.is_empty() => {
                    let n = this.buf.len().min(rem);
                    this.buf.drain(..n);
                    this.phase = if rem - n == 0 {
                        RespPhase::Ready
                    } else {
                        RespPhase::Addons(rem - n)
                    };
                    continue;
                }
                _ => {}
            }

            let mut tmp = [0u8; 1024];
            let mut rb = ReadBuf::new(&mut tmp);
            match Pin::new(&mut this.io).poll_read(cx, &mut rb) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(())) => {
                    if rb.filled().is_empty() {
                        return Poll::Ready(Ok(()));
                    }
                    this.buf.extend_from_slice(rb.filled());
                }
            }
        }
    }
}

#[cfg(feature = "client")]
impl<S: AsyncWrite + Unpin> AsyncWrite for VlessClientResponseStripper<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().io).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().io).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().io).poll_shutdown(cx)
    }
}
