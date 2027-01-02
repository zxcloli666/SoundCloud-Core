use std::collections::{BTreeMap, HashMap};
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::mpsc;

use crate::error::VlessError;

const SESSION_CHANNEL_CAP: usize = 64;

struct SessionState {
    tx: mpsc::Sender<Vec<u8>>,
    rx: Option<mpsc::Receiver<Vec<u8>>>,
    next_seq: u64,
    pending_packets: BTreeMap<u64, Vec<u8>>,
}

#[derive(Clone, Default)]
pub struct XhttpSessionHub {
    sessions: Arc<Mutex<HashMap<String, SessionState>>>,
}

impl XhttpSessionHub {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn take_downstream_rx(&self, session_id: &str) -> Result<mpsc::Receiver<Vec<u8>>, VlessError> {
        let mut map = self.sessions.lock().expect("hub lock");
        let entry = map
            .entry(session_id.to_owned())
            .or_insert_with(new_session_state);
        entry
            .rx
            .take()
            .ok_or_else(|| VlessError::Transport("duplicate xhttp session GET".into()))
    }

    pub fn upstream_tx(&self, session_id: &str) -> mpsc::Sender<Vec<u8>> {
        let mut map = self.sessions.lock().expect("hub lock");
        map.entry(session_id.to_owned())
            .or_insert_with(new_session_state)
            .tx
            .clone()
    }

    pub async fn push_packet(&self, session_id: &str, seq: u64, data: Vec<u8>) -> Result<(), VlessError> {
        let (tx, ready) = {
            let mut map = self.sessions.lock().expect("hub lock");
            let entry = map
                .entry(session_id.to_owned())
                .or_insert_with(new_session_state);
            if seq < entry.next_seq {
                return Ok(());
            }
            entry.pending_packets.insert(seq, data);
            let mut ready = Vec::new();
            while let Some(chunk) = entry.pending_packets.remove(&entry.next_seq) {
                entry.next_seq += 1;
                ready.push(chunk);
            }
            (entry.tx.clone(), ready)
        };
        for chunk in ready {
            tx.send(chunk)
                .await
                .map_err(|_| VlessError::Transport("xhttp session closed".into()))?;
        }
        Ok(())
    }

    pub fn remove(&self, session_id: &str) {
        if let Ok(mut map) = self.sessions.lock() {
            map.remove(session_id);
        }
    }
}

fn new_session_state() -> SessionState {
    let (tx, rx) = mpsc::channel(SESSION_CHANNEL_CAP);
    SessionState {
        tx,
        rx: Some(rx),
        next_seq: 0,
        pending_packets: BTreeMap::new(),
    }
}

pub struct SplitChannelStream<W> {
    rx: mpsc::Receiver<Vec<u8>>,
    buf: Vec<u8>,
    pos: usize,
    writer: W,
    on_drop: Option<(XhttpSessionHub, String)>,
}

impl<W> SplitChannelStream<W> {
    pub fn new(rx: mpsc::Receiver<Vec<u8>>, writer: W, hub: XhttpSessionHub, sid: String) -> Self {
        Self {
            rx,
            buf: Vec::new(),
            pos: 0,
            writer,
            on_drop: Some((hub, sid)),
        }
    }
}

impl<W> Drop for SplitChannelStream<W> {
    fn drop(&mut self) {
        if let Some((hub, sid)) = self.on_drop.take() {
            hub.remove(&sid);
        }
    }
}

impl<W: Unpin> AsyncRead for SplitChannelStream<W> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        loop {
            if this.pos < this.buf.len() {
                let avail = &this.buf[this.pos..];
                let n = avail.len().min(buf.remaining());
                buf.put_slice(&avail[..n]);
                this.pos += n;
                if this.pos == this.buf.len() {
                    this.buf.clear();
                    this.pos = 0;
                }
                return Poll::Ready(Ok(()));
            }
            match this.rx.poll_recv(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(None) => return Poll::Ready(Ok(())),
                Poll::Ready(Some(chunk)) => {
                    this.buf = chunk;
                    this.pos = 0;
                }
            }
        }
    }
}

impl<W: AsyncWrite + Unpin> AsyncWrite for SplitChannelStream<W> {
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
