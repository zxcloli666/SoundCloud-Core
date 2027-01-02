use std::future::Future;
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::error::VlessError;
use crate::transport::httpupgrade::read_http_head;
use crate::transport::xhttp::chunked::ChunkedStream;
use crate::transport::{AsyncIo, BoxStream};

pub async fn connect_xhttp_stream_one<S: AsyncIo + 'static>(
    mut stream: S,
    host: &str,
    path: &str,
) -> Result<BoxStream, VlessError> {
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nTransfer-Encoding: chunked\r\nContent-Type: application/octet-stream\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await?;
    stream.flush().await?;

    let (head, leftover) = read_http_head(&mut stream).await?;
    expect_http_200(&head)?;
    Ok(Box::new(ChunkedStream::new(stream, leftover)))
}

pub async fn connect_xhttp_stream_up<S: AsyncIo + 'static>(
    mut down_stream: S,
    mut up_stream: S,
    host: &str,
    base_path: &str,
) -> Result<BoxStream, VlessError> {
    let sid = random_session_id();
    let full_path = join_path(base_path, &sid);

    let get_req = format!("GET {full_path} HTTP/1.1\r\nHost: {host}\r\n\r\n");
    let post_req = format!(
        "POST {full_path} HTTP/1.1\r\nHost: {host}\r\nTransfer-Encoding: chunked\r\nContent-Type: application/octet-stream\r\n\r\n"
    );
    down_stream.write_all(get_req.as_bytes()).await?;
    down_stream.flush().await?;
    up_stream.write_all(post_req.as_bytes()).await?;
    up_stream.flush().await?;

    let (head, leftover) = read_http_head(&mut down_stream).await?;
    expect_http_200(&head)?;

    let down = ChunkedStream::new(down_stream, leftover);
    let up = ChunkedStream::new(up_stream, Vec::new());
    Ok(Box::new(SplitIo {
        reader: down,
        writer: up,
    }))
}

pub async fn connect_xhttp_packet_up<F, Fut>(
    dial: F,
    host: String,
    base_path: String,
) -> Result<BoxStream, VlessError>
where
    F: Fn() -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<BoxStream, VlessError>> + Send + 'static,
{
    let sid = random_session_id();
    let get_path = join_path(&base_path, &sid);

    let mut down_stream = dial().await?;
    let get_req = format!("GET {get_path} HTTP/1.1\r\nHost: {host}\r\n\r\n");
    down_stream.write_all(get_req.as_bytes()).await?;
    down_stream.flush().await?;
    let (head, leftover) = read_http_head(&mut down_stream).await?;
    expect_http_200(&head)?;
    let down = ChunkedStream::new(down_stream, leftover);

    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(32);
    tokio::spawn(async move {
        let mut seq = 0u64;
        let mut conn: Option<BoxStream> = None;
        while let Some(chunk) = rx.recv().await {
            if conn.is_none() {
                match dial().await {
                    Ok(c) => conn = Some(c),
                    Err(_) => break,
                }
            }
            let pkt_path = format!("{get_path}/{seq}");
            let req = format!(
                "POST {pkt_path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
                chunk.len()
            );
            let stream = conn.as_mut().unwrap();
            if stream.write_all(req.as_bytes()).await.is_err()
                || stream.write_all(&chunk).await.is_err()
                || stream.flush().await.is_err()
            {
                break;
            }
            match read_http_head(stream).await {
                Ok((resp_head, _)) if expect_http_200(&resp_head).is_ok() => {
                    seq += 1;
                }
                _ => break,
            }
        }
    });

    Ok(Box::new(PacketUpStream {
        reader: down,
        tx: Some(tx),
        reserve: None,
    }))
}

struct SplitIo<R, W> {
    reader: R,
    writer: W,
}

impl<R: AsyncRead + Unpin, W: Unpin> AsyncRead for SplitIo<R, W> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().reader).poll_read(cx, buf)
    }
}

impl<R: Unpin, W: AsyncWrite + Unpin> AsyncWrite for SplitIo<R, W> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().writer).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().writer).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().writer).poll_shutdown(cx)
    }
}

type ReserveFut =
    Pin<Box<dyn Future<Output = Result<mpsc::OwnedPermit<Vec<u8>>, mpsc::error::SendError<()>>> + Send>>;

struct PacketUpStream<R> {
    reader: R,
    tx: Option<mpsc::Sender<Vec<u8>>>,
    reserve: Option<ReserveFut>,
}

impl<R: AsyncRead + Unpin> AsyncRead for PacketUpStream<R> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().reader).poll_read(cx, buf)
    }
}

impl<R: Unpin> AsyncWrite for PacketUpStream<R> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        let this = self.get_mut();
        if this.reserve.is_none() {
            let Some(tx) = this.tx.clone() else {
                return Poll::Ready(Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "xhttp stream shut down",
                )));
            };
            this.reserve = Some(Box::pin(tx.reserve_owned()));
        }
        let fut = this.reserve.as_mut().unwrap();
        match fut.as_mut().poll(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Ok(permit)) => {
                this.reserve = None;
                permit.send(buf.to_vec());
                Poll::Ready(Ok(buf.len()))
            }
            Poll::Ready(Err(_)) => {
                this.reserve = None;
                Poll::Ready(Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "xhttp upload closed",
                )))
            }
        }
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        this.reserve = None;
        this.tx = None;
        Poll::Ready(Ok(()))
    }
}

fn expect_http_200(head: &[u8]) -> Result<(), VlessError> {
    let mut headers = [httparse::EMPTY_HEADER; 32];
    let mut resp = httparse::Response::new(&mut headers);
    match resp.parse(head) {
        Ok(httparse::Status::Complete(_)) if resp.code == Some(200) => Ok(()),
        Ok(httparse::Status::Complete(_)) => Err(VlessError::Transport(format!(
            "xhttp server returned status {:?}",
            resp.code
        ))),
        _ => Err(VlessError::Transport("invalid xhttp response".into())),
    }
}

fn join_path(base: &str, seg: &str) -> String {
    let trimmed = base.trim_end_matches('/');
    format!("{trimmed}/{seg}")
}

fn random_session_id() -> String {
    let mut b = [0u8; 16];
    let _ = getrandom::fill(&mut b);
    Uuid::from_bytes(b).to_string()
}
