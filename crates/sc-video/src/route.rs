use std::io::SeekFrom;
use std::path::Path;
use std::sync::Arc;

use bytes::Bytes;
use futures_util::stream;
use sc_app::{App, Chunks, Request, Response, Span};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::cache::VideoCache;
use crate::reel::{ReaderGuard, Reel};
use crate::source::is_file_name;
use crate::video::Video;

const CHUNK: usize = 256 * 1024;
const CONTENT_TYPE: &str = "video/mp4";
const NO_STORE: &str = "no-store";
const NOSNIFF: &str = "nosniff";

pub(crate) async fn serve(app: App, request: Request) -> Response {
    let cache = app.state::<Video>().cache();
    serve_with(&cache, request).await
}

pub async fn serve_with(cache: &Arc<VideoCache>, request: Request) -> Response {
    let name = request.path.trim_start_matches('/');
    if !is_file_name(name) {
        return plain(404);
    }
    let Some(Open {
        mut file,
        len,
        reel,
        guard,
    }) = open(cache, name).await
    else {
        return plain(404);
    };
    let Some(span) = Span::of(request.header("range"), len) else {
        return Response::unsatisfiable(len)
            .header("cache-control", NO_STORE)
            .header("x-content-type-options", NOSNIFF);
    };
    if file.seek(SeekFrom::Start(span.start)).await.is_err() {
        return plain(500);
    }
    let reading = Reading {
        reader: cache.new_reader(),
        cache: cache.clone(),
        reel,
        _guard: guard,
        file,
        at: span.start,
        end: span.start + span.count,
    };
    Response::span(span, CONTENT_TYPE, reading.chunks())
        .header("cache-control", NO_STORE)
        .header("x-content-type-options", NOSNIFF)
}

struct Open {
    file: File,
    len: u64,
    reel: Option<Arc<Reel>>,
    guard: Option<ReaderGuard>,
}

async fn open(cache: &Arc<VideoCache>, name: &str) -> Option<Open> {
    let path = cache.dir().join(name);
    if let Some(open) = open_whole(cache, name, &path).await {
        return Some(open);
    }
    let Some(reel) = cache.reel(name) else {
        return open_whole(cache, name, &path).await;
    };
    if reel.total().is_none() {
        reel.opened().await.ok()?;
    }
    let Some(guard) = reel.attach_reader() else {
        reel.wait_closed().await;
        return open_whole(cache, name, &path).await;
    };
    match File::open(reel.part()).await {
        Ok(file) => Some(Open {
            file,
            len: reel.total()?,
            reel: Some(reel),
            guard: Some(guard),
        }),
        Err(_) => {
            drop(guard);
            reel.wait_closed().await;
            open_whole(cache, name, &path).await
        }
    }
}

async fn open_whole(cache: &Arc<VideoCache>, name: &str, path: &Path) -> Option<Open> {
    let file = File::open(path).await.ok()?;
    let meta = file.metadata().await.ok()?;
    if !meta.is_file() {
        return None;
    }
    cache.touch_cached(name);
    Some(Open {
        file,
        len: meta.len(),
        reel: None,
        guard: None,
    })
}

struct Reading {
    reader: u64,
    cache: Arc<VideoCache>,
    reel: Option<Arc<Reel>>,
    _guard: Option<ReaderGuard>,
    file: File,
    at: u64,
    end: u64,
}

impl Reading {
    fn chunks(self) -> Chunks {
        Box::pin(stream::try_unfold(self, |mut reading| async move {
            if reading.at == reading.end {
                return Ok(None);
            }
            let until = reading.until().await?;
            let most = CHUNK.min((until - reading.at) as usize);
            let mut buf = vec![0u8; most];
            let read = reading.file.read(&mut buf).await?;
            if read == 0 {
                return Ok(None);
            }
            buf.truncate(read);
            reading.at += read as u64;
            Ok(Some((Bytes::from(buf), reading)))
        }))
    }

    async fn until(&self) -> std::io::Result<u64> {
        let Some(reel) = &self.reel else {
            return Ok(self.end);
        };
        self.cache
            .ready(reel, self.reader, self.at)
            .await
            .map(|end| end.min(self.end))
            .map_err(std::io::Error::other)
    }
}

fn plain(status: u16) -> Response {
    Response::new(status)
        .header("cache-control", NO_STORE)
        .header("x-content-type-options", NOSNIFF)
}
