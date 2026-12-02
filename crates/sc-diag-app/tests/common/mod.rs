#![allow(dead_code)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use sc_api::Api;
use sc_api::testing::{Reply, Server, app_builder, endpoints, net};
use sc_app::App;
use sc_audio::{Engine, EngineConfig};
use sc_auth::Auth;
use sc_cache::{Bases, Cache, Deps as CacheDeps, Prefs};
use sc_net::Net;
use sc_netcheck::{NetCheck, NetCheckConfig};
use sc_player::{Pace, Parts, Player, Timing};
use sc_settings::SettingsHandle;
use sc_store::Store;
use tempfile::TempDir;
use tokio::sync::watch;

use sc_diag_app::{AppMeta, DiagConfig, DiagDeps, DiagHandle};

pub const DEADLINE: Duration = Duration::from_secs(30);

pub struct Rig {
    pub app: App,
    pub net: Net,
    pub api: Api,
    pub auth: Auth,
    pub settings: SettingsHandle,
    pub netcheck: NetCheck,
    pub cache: Cache,
    pub player: Player,
    pub engine: Engine,
    pub diag: DiagHandle,
    pub server: Server,
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
    pub downloads_dir: PathBuf,
    pub _prefs: watch::Sender<Prefs>,
    pub _dir: TempDir,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.diag.shutdown();
    }
}

pub struct RigOptions {
    pub send_error_reports: bool,
    pub flush_interval: Duration,
    pub seed_panic: Option<(String, String)>,
}

impl Default for RigOptions {
    fn default() -> Self {
        Self {
            send_error_reports: true,
            flush_interval: Duration::from_secs(60),
            seed_panic: None,
        }
    }
}

pub async fn build_rig(
    answer: impl Fn(&sc_api::testing::Hit) -> Reply + Send + Sync + 'static,
    options: RigOptions,
) -> Rig {
    let dir = TempDir::new().unwrap();
    let data_dir = dir.path().join("data");
    let log_dir = dir.path().join("logs");
    let downloads_dir = dir.path().join("downloads");
    std::fs::create_dir_all(&data_dir).unwrap();
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::create_dir_all(&downloads_dir).unwrap();

    if let Some((message, stack)) = &options.seed_panic {
        sc_diag_app::panic::remember_in(&data_dir, message, stack).unwrap();
    }

    let server = Server::start(answer).await;
    let net = net(dir.path());
    let base = &server.base;
    let api = Api::new(net.clone(), endpoints(base, base, base));
    let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(20));

    let mut builder = app_builder(dir.path());
    let settings = sc_settings::register(&mut builder, &store, Some("ru")).unwrap();
    if !options.send_error_reports {
        settings
            .update(|current| {
                current.send_error_reports = false;
                Ok(())
            })
            .unwrap();
    }
    sc_api::register(&mut builder, &store, &api).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let netcheck = sc_netcheck::register(
        &mut builder,
        net.clone(),
        NetCheckConfig {
            install: "test".into(),
            data_dir: Some(data_dir.clone()),
            ..NetCheckConfig::default()
        },
    );
    let player = sc_player::register(&mut builder, &store, &api, Timing::default()).unwrap();
    let (prefs, prefs_rx) = watch::channel(Prefs::default());
    let cache = sc_cache::register(
        &mut builder,
        CacheDeps {
            net: net.clone(),
            api: api.clone(),
            auth: auth.clone(),
            store: store.clone(),
            bases: Bases {
                api: base.clone(),
                api_star: base.clone(),
                stream: base.clone(),
                stream_star: base.clone(),
                storage: base.clone(),
                storage_star: base.clone(),
            },
            roots: None,
            transcoder: None,
            decryptor: None,
            prefs: prefs_rx,
            playing: player.playing(),
        },
    )
    .unwrap();
    let engine = Engine::start(EngineConfig {
        cache_dir: None,
        silent: true,
    });
    sc_player::bind(
        &mut builder,
        &player,
        Parts {
            engine: engine.clone(),
            cache: cache.clone(),
            auth: auth.clone(),
            scrobbler: None,
            local: None,
            pace: Pace::default(),
        },
    );

    let mut config = DiagConfig::new(
        data_dir.clone(),
        log_dir.clone(),
        AppMeta {
            version: "8.7.0".into(),
            os: std::env::consts::OS.into(),
            os_version: "15.0".into(),
            arch: std::env::consts::ARCH.into(),
            install: "dmg".into(),
        },
    );
    config.downloads_dir = Some(downloads_dir.clone());
    config.flush_interval = options.flush_interval;

    let diag = sc_diag_app::register(
        &mut builder,
        config,
        DiagDeps {
            net: net.clone(),
            api: api.clone(),
            auth: auth.clone(),
            settings: settings.clone(),
            netcheck: Some(netcheck.clone()),
            cache: Some(cache.clone()),
        },
    )
    .unwrap();

    Rig {
        app: builder.build(),
        net,
        api,
        auth,
        settings,
        netcheck,
        cache,
        player,
        engine,
        diag,
        server,
        data_dir,
        log_dir,
        downloads_dir,
        _prefs: prefs,
        _dir: dir,
    }
}

pub async fn wait_until(mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + DEADLINE;
    while !check() {
        assert!(Instant::now() < deadline, "timed out after {DEADLINE:?}");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}
