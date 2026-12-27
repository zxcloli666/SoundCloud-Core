mod server;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use futures_util::future::{BoxFuture, FutureExt};
use sc_api::testing::{app_builder, endpoints, net};
use sc_api::{Api, Session};
use sc_app::Builder;
use sc_store::Store;
use tempfile::TempDir;
use tokio::sync::watch;

pub(crate) use self::server::{Hit, Reply, Server};

use crate::audio::MIN_AUDIO_SIZE;
use crate::bases::Bases;
use crate::cache::{Cache, Parts};
use crate::meta::{Metadata, PlaybackQuality, write_meta};
use crate::offline::{self, Offline};
use crate::ports::{Decryptor, ExportJob, Transcoder};
use crate::prefs::Prefs;
use crate::roots::Roots;
use crate::sync::lock;
use crate::types::{BulkView, DownloadProgress, Saved, TranscodeStatus, TranscoderState};

pub(crate) struct Rig {
    pub cache: Cache,
    pub api: Api,
    _prefs: watch::Sender<Prefs>,
    _playing: watch::Sender<Option<String>>,
    pub(crate) _builder: Builder,
    pub dir: TempDir,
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
    fixture_full(name, bases, transcoder, None)
}

pub(crate) fn fixture_full(
    name: &str,
    bases: Bases,
    transcoder: Option<Arc<dyn Transcoder>>,
    decryptor: Option<Arc<dyn Decryptor>>,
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
    let forge = builder.slice("cache.forge", TranscodeStatus::default());
    let bulk_view = builder.slice("cache.bulk", BulkView::default());
    let bulk_finished = builder.event("cache.bulk_finished");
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
        decryptor,
        prefs: prefs_rx,
        playing: playing_rx,
        saved,
        forge,
        downloads,
        bulk_view,
        bulk_finished,
        offline: Offline::new(doc, offline_slice),
    });
    Rig {
        cache,
        api,
        _prefs: prefs,
        _playing: playing,
        _builder: builder,
        dir,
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
