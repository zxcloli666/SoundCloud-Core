use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::{BoxFuture, FutureExt};
use sc_api::Api;
use sc_api::testing::{app_builder, endpoints, net};
use sc_app::{App, Change};
use sc_cache::{
    Bases, Cache, CollectionKind, CollectionMeta, Deps, ExportJob, FORGE_KEY, Prefs, Roots,
    Transcoder, TranscoderState, register,
};
use sc_model::Track;
use sc_store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::runtime::Handle;
use tokio::sync::watch;

struct FakeTranscoder {
    state: watch::Sender<TranscoderState>,
}

impl FakeTranscoder {
    fn new(initial: TranscoderState) -> Arc<Self> {
        Arc::new(Self {
            state: watch::Sender::new(initial),
        })
    }

    fn set(&self, next: TranscoderState) {
        self.state.send_replace(next);
    }
}

impl Transcoder for FakeTranscoder {
    fn state(&self) -> watch::Receiver<TranscoderState> {
        self.state.subscribe()
    }

    fn mp3_supported(&self) -> BoxFuture<'static, bool> {
        async { false }.boxed()
    }

    fn to_m4a(&self, input: PathBuf, dest: PathBuf) -> BoxFuture<'static, Result<(), String>> {
        async move {
            std::fs::copy(&input, &dest)
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        .boxed()
    }

    fn probe_duration_ms(&self, _: PathBuf) -> BoxFuture<'static, Option<u64>> {
        async { Some(180_000) }.boxed()
    }

    fn export(&self, job: ExportJob) -> BoxFuture<'static, Result<(), String>> {
        async move {
            std::fs::copy(&job.audio, &job.dest)
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        .boxed()
    }
}

struct Rig {
    app: App,
    cache: Cache,
    roots: Roots,
    transcoder: Arc<FakeTranscoder>,
    _prefs: watch::Sender<Prefs>,
    _playing: watch::Sender<Option<String>>,
    _dir: TempDir,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let net = net(dir.path());
    let closed = "http://127.0.0.1:1";
    let api = Api::new(net.clone(), endpoints(closed, closed, closed));
    let store = Store::new(dir.path().join("state"), Handle::current())
        .with_throttle(Duration::from_millis(20));
    let mut builder = app_builder(dir.path());
    sc_api::register(&mut builder, &store, &api).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let roots = Roots::under(&dir.path().join("audio-root"));
    let (prefs, prefs_rx) = watch::channel(Prefs::default());
    let (playing, playing_rx) = watch::channel(None);
    let transcoder = FakeTranscoder::new(TranscoderState::Preparing);
    let cache = register(
        &mut builder,
        Deps {
            net,
            api,
            auth,
            store,
            bases: Bases::default(),
            roots: Some(roots.clone()),
            transcoder: Some(transcoder.clone()),
            decryptor: None,
            prefs: prefs_rx,
            playing: playing_rx,
        },
    )
    .unwrap();
    Rig {
        app: builder.build(),
        cache,
        roots,
        transcoder,
        _prefs: prefs,
        _playing: playing,
        _dir: dir,
    }
}

fn forge_slice(app: &App) -> Value {
    app.store()
        .get(FORGE_KEY)
        .map(|s| (*s.value).clone())
        .unwrap()
}

fn track(id: i64) -> Track {
    serde_json::from_value(json!({
        "id": id,
        "urn": format!("soundcloud:tracks:{id}"),
        "title": format!("Track {id}"),
        "duration": 180_000,
        "user": { "id": 1, "urn": "soundcloud:users:1", "username": "Artist" }
    }))
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn forge_slice_follows_transcoder_state_clear_and_skips_duplicates() {
    let rig = rig();
    assert_eq!(forge_slice(&rig.app)["ffmpeg"], "preparing");

    let mut bus = rig.app.store().bus().subscribe();
    rig.cache.refresh_saved();
    let deadline = tokio::time::Instant::now() + Duration::from_millis(80);
    loop {
        let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
        if rem.is_zero() {
            break;
        }
        match tokio::time::timeout(rem, bus.recv()).await {
            Ok(Ok(Change::Slice(s))) if &*s.key == FORGE_KEY => {
                panic!("unexpected duplicate FORGE_KEY emission");
            }
            Ok(Ok(_)) => continue,
            _ => break,
        }
    }

    rig.transcoder.set(TranscoderState::Ready);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while forge_slice(&rig.app)["ffmpeg"] != "ready" {
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(15)).await;
    }

    let file = rig.roots.audio.join("soundcloud_tracks_10.audio");
    std::fs::write(&file, vec![0x11u8; 8192]).unwrap();
    rig.cache.refresh_saved();
    assert_eq!(forge_slice(&rig.app)["clean"], 1);
    assert_eq!(forge_slice(&rig.app)["clean_bytes"], 8192);

    rig.cache.clear_cache();
    assert_eq!(forge_slice(&rig.app)["clean"], 0);
    assert_eq!(forge_slice(&rig.app)["clean_bytes"], 0);

    let mut updates = 0usize;
    while let Ok(change) = bus.try_recv() {
        if matches!(change, Change::Slice(s) if &*s.key == FORGE_KEY) {
            updates += 1;
        }
    }
    assert!(updates >= 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn remove_collection_and_orphans_keeps_liked_and_shared_tracks() {
    let rig = rig();
    let t1 = track(1);
    let t2 = track(2);
    let t3 = track(3);
    for id in [1, 2, 3] {
        let p = rig
            .roots
            .liked
            .join(format!("soundcloud_tracks_{id}.audio"));
        std::fs::write(&p, vec![0x22u8; 8192]).unwrap();
    }
    rig.cache
        .offline_remember_liked_urn(&t1.urn, Some(t1.clone()));
    rig.cache.offline_remember_collection(
        "playlist:a",
        CollectionMeta {
            kind: CollectionKind::Playlist,
            title: "A".into(),
            author: "One".into(),
            artwork_url: None,
        },
        vec![t1.clone(), t2.clone(), t3.clone()],
    );
    rig.cache.offline_remember_collection(
        "playlist:b",
        CollectionMeta {
            kind: CollectionKind::Playlist,
            title: "B".into(),
            author: "Two".into(),
            artwork_url: None,
        },
        vec![t2.clone()],
    );

    let removed = rig.cache.remove_collection_and_orphans("playlist:a");
    assert_eq!(removed, 1);
    assert!(rig.cache.is_cached(&t1.urn));
    assert!(rig.cache.is_cached(&t2.urn));
    assert!(!rig.cache.is_cached(&t3.urn));
    assert_eq!(rig.cache.offline_view().collections.len(), 1);
    assert_eq!(forge_slice(&rig.app)["clean"], 2);
}
