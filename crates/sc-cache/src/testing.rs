use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::{BoxFuture, FutureExt};
use sc_api::testing::{app_builder, endpoints, net};
use sc_api::{Api, Session};
use sc_app::Builder;
use sc_store::Store;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use crate::audio::MIN_AUDIO_SIZE;
use crate::bases::Bases;
use crate::cache::{Cache, Parts};
use crate::meta::{Metadata, PlaybackQuality, write_meta};
use crate::offline::{self, Offline};
use crate::ports::{ExportJob, Transcoder};
use crate::prefs::Prefs;
use crate::roots::Roots;
use crate::sync::lock;
use crate::types::{BulkView, DownloadProgress, Saved, TranscoderState};

pub(crate) struct Rig {
    pub dir: TempDir,
    pub cache: Cache,
    pub api: Api,
    _prefs: watch::Sender<Prefs>,
    _playing: watch::Sender<Option<String>>,
    _builder: Builder,
}

impl Rig {
    pub(crate) fn sign_in(&self, premium: bool) {
        self.api.set_session(Some(Session {
            token: "session-token".into(),
            premium,
        }));
    }
}

pub(crate) fn server_bases(server: &Server) -> Bases {
    let base = server.base.clone();
    Bases {
        api: base.clone(),
        api_star: base.clone(),
        stream: base.clone(),
        stream_star: base.clone(),
        storage: base.clone(),
        storage_star: base,
    }
}

pub(crate) fn fixture(name: &str) -> Rig {
    fixture_with(name, Bases::default(), None)
}

pub(crate) fn fixture_with(
    name: &str,
    bases: Bases,
    transcoder: Option<Arc<dyn Transcoder>>,
) -> Rig {
    let dir = tempfile::Builder::new()
        .prefix(&format!("sc-cache-{name}-"))
        .tempdir()
        .unwrap();
    let net = net(dir.path());
    let api = Api::new(
        net.clone(),
        endpoints(
            "http://127.0.0.1:1",
            "http://127.0.0.1:1",
            "http://127.0.0.1:1",
        ),
    );
    let mut builder = app_builder(dir.path());
    let store = Store::new(dir.path().join("store"), tokio::runtime::Handle::current());
    let doc = offline::open(&store, &dir.path().join("data")).unwrap();
    let offline_slice = builder.slice("cache.offline", Offline::initial(&doc));
    let saved = builder.slice("cache.saved", Saved::default());
    let bulk_view = builder.slice("cache.bulk", BulkView::default());
    let downloads = builder.family::<DownloadProgress>("download:");
    let (prefs, prefs_rx) = watch::channel(Prefs::default());
    let (playing, playing_rx) = watch::channel(None);
    let roots = Roots::under(&dir.path().join("audio-root"));
    roots.create().unwrap();
    let cache = Cache::new(Parts {
        roots,
        net: net.clone(),
        api: api.clone(),
        bases,
        transcoder,
        decryptor: None,
        prefs: prefs_rx,
        playing: playing_rx,
        saved,
        downloads,
        bulk_view,
        offline: Offline::new(doc, offline_slice),
    });
    Rig {
        dir,
        cache,
        api,
        _prefs: prefs,
        _playing: playing,
        _builder: builder,
    }
}

pub(crate) fn clean_file(cache: &Cache, urn: &str) -> PathBuf {
    let path = cache.file_path(urn);
    std::fs::write(&path, vec![0u8; MIN_AUDIO_SIZE as usize]).unwrap();
    path
}

pub(crate) async fn cached_clean_file(cache: &Cache, urn: &str, duration_ms: u64) -> PathBuf {
    let path = clean_file(cache, urn);
    let meta = Metadata {
        quality: PlaybackQuality::Sq,
        source: None,
        liked: false,
        expected_duration_ms: None,
        duration_ms: Some(duration_ms),
    };
    write_meta(&path, &meta).await;
    path
}

pub(crate) fn audio(len: usize) -> Vec<u8> {
    let mut body = b"ID3".to_vec();
    body.resize(len, 0);
    body
}

#[derive(Clone, Debug)]
pub(crate) struct Hit {
    pub path: String,
    pub headers: Vec<(String, String)>,
}

#[derive(Clone)]
pub(crate) struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    cut_after: Option<usize>,
    stall: Option<(usize, Duration)>,
}

impl Reply {
    pub(crate) fn status(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: b"reply".to_vec(),
            cut_after: None,
            stall: None,
        }
    }

    pub(crate) fn body(body: Vec<u8>) -> Self {
        Self {
            body,
            ..Self::status(200)
        }
    }

    pub(crate) fn audio(len: usize) -> Self {
        Self::body(audio(len))
    }

    pub(crate) fn json(status: u16, body: &str) -> Self {
        Self::body(body.as_bytes().to_vec())
            .with_status(status)
            .header("content-type", "application/json")
    }

    pub(crate) fn redirect(location: &str) -> Self {
        Self::status(307).header("location", location)
    }

    fn with_status(mut self, status: u16) -> Self {
        self.status = status;
        self
    }

    pub(crate) fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    pub(crate) fn cut_after(mut self, bytes: usize) -> Self {
        self.cut_after = Some(bytes);
        self
    }

    pub(crate) fn stall_after(mut self, bytes: usize, pause: Duration) -> Self {
        self.stall = Some((bytes, pause));
        self
    }
}

type Answer = dyn Fn(&Hit) -> Reply + Send + Sync;

pub(crate) struct Server {
    pub base: String,
    hits: Arc<Mutex<Vec<Hit>>>,
    total: Arc<AtomicUsize>,
}

impl Server {
    pub(crate) async fn start(answer: impl Fn(&Hit) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let answer: Arc<Answer> = Arc::new(answer);
        let hits = Arc::new(Mutex::new(Vec::new()));
        let total = Arc::new(AtomicUsize::new(0));
        let (kept, counted) = (hits.clone(), total.clone());
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(serve(socket, answer.clone(), kept.clone(), counted.clone()));
            }
        });
        Self { base, hits, total }
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    pub(crate) fn hits(&self) -> Vec<Hit> {
        lock(&self.hits).clone()
    }

    pub(crate) fn total(&self) -> usize {
        self.total.load(Ordering::SeqCst)
    }

    pub(crate) fn count(&self, path: &str) -> usize {
        self.hits()
            .iter()
            .filter(|hit| hit.path.split('?').next() == Some(path))
            .count()
    }
}

async fn serve(
    mut socket: TcpStream,
    answer: Arc<Answer>,
    hits: Arc<Mutex<Vec<Hit>>>,
    total: Arc<AtomicUsize>,
) {
    let Some(hit) = read_hit(&mut socket).await else {
        return;
    };
    total.fetch_add(1, Ordering::SeqCst);
    lock(&hits).push(hit.clone());
    let reply = answer(&hit);
    let mut head = format!(
        "HTTP/1.1 {} X\r\ncontent-length: {}\r\nconnection: close\r\n",
        reply.status,
        reply.body.len()
    );
    for (name, value) in &reply.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let _ = socket.write_all(head.as_bytes()).await;
    if let Some(bytes) = reply.cut_after {
        let _ = socket
            .write_all(&reply.body[..bytes.min(reply.body.len())])
            .await;
        return;
    }
    if let Some((bytes, pause)) = reply.stall {
        let _ = socket.write_all(&reply.body[..bytes]).await;
        tokio::time::sleep(pause).await;
        let _ = socket.write_all(&reply.body[bytes..]).await;
    } else {
        let _ = socket.write_all(&reply.body).await;
    }
    let _ = socket.shutdown().await;
}

async fn read_hit(socket: &mut TcpStream) -> Option<Hit> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        if raw.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
        let read = socket.read(&mut buf).await.ok()?;
        if read == 0 {
            return None;
        }
        raw.extend_from_slice(&buf[..read]);
    }
    let head = String::from_utf8_lossy(&raw).into_owned();
    let mut lines = head.split("\r\n");
    let path = lines.next()?.split(' ').nth(1)?.to_string();
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_lowercase(), value.trim().to_string()))
        .collect();
    Some(Hit { path, headers })
}

pub(crate) struct FakeTranscoder {
    state: watch::Sender<TranscoderState>,
    pub duration_ms: Mutex<Option<u64>>,
    pub mp3: bool,
    pub fail_cover: bool,
}

impl FakeTranscoder {
    pub(crate) fn ready() -> Arc<Self> {
        Self::in_state(TranscoderState::Ready)
    }

    pub(crate) fn in_state(state: TranscoderState) -> Arc<Self> {
        Arc::new(Self {
            state: watch::Sender::new(state),
            duration_ms: Mutex::new(Some(180_000)),
            mp3: true,
            fail_cover: false,
        })
    }

    pub(crate) fn set_state(&self, state: TranscoderState) {
        self.state.send_replace(state);
    }
}

impl Transcoder for FakeTranscoder {
    fn state(&self) -> watch::Receiver<TranscoderState> {
        self.state.subscribe()
    }

    fn mp3_supported(&self) -> BoxFuture<'static, bool> {
        let mp3 = self.mp3;
        async move { mp3 }.boxed()
    }

    fn to_m4a(&self, input: PathBuf, dest: PathBuf) -> BoxFuture<'static, Result<(), String>> {
        async move { copy(&input, &dest) }.boxed()
    }

    fn probe_duration_ms(&self, _path: PathBuf) -> BoxFuture<'static, Option<u64>> {
        let duration = *lock(&self.duration_ms);
        async move { duration }.boxed()
    }

    fn export(&self, job: ExportJob) -> BoxFuture<'static, Result<(), String>> {
        let fail = self.fail_cover && job.cover.is_some();
        async move {
            if fail {
                return Err("cover refused".into());
            }
            copy(&job.audio, &job.dest)
        }
        .boxed()
    }
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::copy(from, to)
        .map(|_| ())
        .map_err(|error| error.to_string())
}
