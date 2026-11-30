use std::io::{self, SeekFrom};
use std::path::Path;
use std::pin::Pin;

use bytes::Bytes;
use futures_util::{Stream, stream};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::route::range::Span;

const CHUNK: u64 = 256 * 1024;

pub type Chunks = Pin<Box<dyn Stream<Item = io::Result<Bytes>> + Send>>;

pub enum Body {
    Bytes(Bytes),
    Stream(Chunks),
}

pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Body,
}

impl Response {
    pub fn new(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Body::Bytes(Bytes::new()),
        }
    }

    pub fn bytes(content_type: &str, data: impl Into<Bytes>) -> Self {
        Self {
            body: Body::Bytes(data.into()),
            ..Self::new(200)
        }
        .header("content-type", content_type)
    }

    pub fn stream(content_type: &str, chunks: Chunks) -> Self {
        Self {
            body: Body::Stream(chunks),
            ..Self::new(200)
        }
        .header("content-type", content_type)
    }

    pub fn span(span: Span, content_type: &str, chunks: Chunks) -> Self {
        let response = Self {
            status: if span.partial { 206 } else { 200 },
            ..Self::stream(content_type, chunks)
        }
        .header("content-length", span.count.to_string())
        .header("accept-ranges", "bytes");
        if span.partial {
            response.header("content-range", span.content_range())
        } else {
            response
        }
    }

    pub fn unsatisfiable(len: u64) -> Self {
        Self::new(416).header("content-range", format!("bytes */{len}"))
    }

    pub async fn file(path: &Path, content_type: &str, range: Option<&str>) -> Self {
        let Some((mut file, len)) = open(path).await else {
            return Self::new(404);
        };
        let Some(span) = Span::of(range, len) else {
            return Self::unsatisfiable(len);
        };
        if file.seek(SeekFrom::Start(span.start)).await.is_err() {
            return Self::new(500);
        }
        Self::span(span, content_type, read(file, span.count))
    }

    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_ascii_lowercase(), value.into()));
        self
    }
}

async fn open(path: &Path) -> Option<(File, u64)> {
    let file = File::open(path).await.ok()?;
    let meta = file.metadata().await.ok()?;
    meta.is_file().then_some((file, meta.len()))
}

fn read(file: File, count: u64) -> Chunks {
    Box::pin(stream::try_unfold(
        (file, count),
        |(mut file, left)| async move {
            if left == 0 {
                return Ok(None);
            }
            let mut buf = vec![0u8; left.min(CHUNK) as usize];
            let read = file.read(&mut buf).await?;
            if read == 0 {
                return Ok(None);
            }
            buf.truncate(read);
            Ok(Some((Bytes::from(buf), (file, left - read as u64))))
        },
    ))
}
