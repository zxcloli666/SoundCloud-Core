#![allow(dead_code, unused_imports)]

mod fakes;
mod helpers;
mod worlds;

pub use fakes::{HeldClock, TestNotifier};
pub use helpers::{
    base_reply, me_reply, slice, subscription_reply, track_json, user_of, wait_slice,
};
pub use worlds::{PLAYLIST_URN, Playlists, YmWorld, playlist_reply, sync_api, wait_hits};

use std::sync::Arc;
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Server, app_builder_with, endpoints, net};
use sc_app::App;
use sc_app::testing::ScriptedPicker;
use sc_audio::{Engine, EngineConfig};
use sc_auth::Auth;
use sc_cache::{Bases, Deps as CacheDeps, Prefs};
use sc_import::{Clock, Deps, Endpoints, Import, MemoryVault, Timing, TokenVault};
use sc_library::{Deps as LibraryDeps, Library, Timing as LibraryTiming};
use sc_player::Timing as PlayerTiming;
use sc_store::Store;
use tempfile::TempDir;
use tokio::sync::watch;
use tokio::time::timeout;

pub struct Rig {
    pub app: App,
    pub import: Import,
    pub auth: Auth,
    pub library: Library,
    pub picker: ScriptedPicker,
    pub notifier: TestNotifier,
    pub vault: Arc<MemoryVault>,
    pub clock: HeldClock,
    pub dir: TempDir,
}

impl Rig {
    pub fn vault_token(&self, account: &str) -> Option<String> {
        self.vault.load(account).unwrap()
    }
}

pub struct RigSpec {
    pub api_base: String,
    pub endpoints: Endpoints,
    pub vault: Arc<MemoryVault>,
    pub clock: HeldClock,
    pub timing: Timing,
    pub logged_in: bool,
    pub premium: bool,
}

impl RigSpec {
    pub fn with_api(api_base: String, endpoints: Endpoints) -> Self {
        Self {
            api_base,
            endpoints,
            vault: Arc::new(MemoryVault::default()),
            clock: HeldClock::new(1_700_000_000_000),
            timing: fast_timing(),
            logged_in: true,
            premium: true,
        }
    }
}

pub fn fast_timing() -> Timing {
    Timing {
        sync_interval: Duration::from_secs(6 * 60 * 60),
        sync_tick: Duration::from_secs(3600),
        sync_first_tick: Duration::from_secs(3600),
        sync_backoff_start: Duration::from_secs(15 * 60),
        sync_stagger: Duration::from_secs(17 * 60),
        match_retry_pause: Duration::ZERO,
        match_retry_max: Duration::from_millis(50),
        spotify_retry_pause: Duration::ZERO,
        ym_retry_pause: Duration::ZERO,
        vk_retry_pause: Duration::ZERO,
        conflict_retry_pause: Duration::ZERO,
        session_persist_delay: Duration::ZERO,
        pending_ttl: Duration::from_secs(24 * 60 * 60),
        pending_gone_ttl: Duration::from_secs(60 * 60),
    }
}

pub async fn build_rig(spec: RigSpec) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    build_rig_in(dir, spec).await
}

pub async fn build_rig_in(dir: TempDir, spec: RigSpec) -> Rig {
    let closed = Server::closed().await;
    let net_handle = net(dir.path());
    let api = Api::new(
        net_handle.clone(),
        endpoints(&spec.api_base, &spec.api_base, &closed),
    );
    let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(5));
    let picker = ScriptedPicker::default();
    let mut builder = app_builder_with(dir.path(), Arc::new(picker.clone()));
    sc_net::register(&mut builder, &net_handle);
    sc_api::register(&mut builder, &store, &api).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let settings = sc_settings::register(&mut builder, &store, None).unwrap();
    let (_tx, prefs) = watch::channel(Prefs::default());
    let player = sc_player::register(&mut builder, &store, &api, PlayerTiming::default()).unwrap();
    let cache = sc_cache::register(
        &mut builder,
        CacheDeps {
            net: net_handle.clone(),
            api: api.clone(),
            auth: auth.clone(),
            store: store.clone(),
            bases: Bases {
                api: spec.api_base.clone(),
                api_star: spec.api_base.clone(),
                stream: closed.clone(),
                stream_star: closed.clone(),
                storage: closed.clone(),
                storage_star: closed.clone(),
            },
            roots: None,
            transcoder: None,
            decryptor: None,
            prefs,
            playing: player.playing(),
        },
    )
    .unwrap();
    let _engine = Engine::start(EngineConfig {
        cache_dir: None,
        silent: true,
    });
    let library = sc_library::register(
        &mut builder,
        LibraryDeps {
            store: store.clone(),
            api: api.clone(),
            auth: auth.clone(),
            player,
            settings: settings.clone(),
            cache,
            timing: LibraryTiming {
                sync_poll: Duration::from_secs(3600),
                sync_after_write: Duration::from_secs(3600),
                release_first: Duration::from_secs(3600),
                release_every: Duration::from_secs(3600),
                ..LibraryTiming::default()
            },
            notifier: None,
        },
    )
    .unwrap();
    let notifier = TestNotifier::default();
    let vault_dyn: Arc<dyn TokenVault> = spec.vault.clone();
    let clock_dyn: Arc<dyn Clock> = Arc::new(spec.clock.clone());
    let import = sc_import::register(
        &mut builder,
        Deps {
            store,
            net: net_handle,
            api: api.clone(),
            auth: auth.clone(),
            library: library.clone(),
            settings,
            notifier: Arc::new(notifier.clone()),
            vault: vault_dyn,
            clock: clock_dyn,
            endpoints: spec.endpoints,
            timing: spec.timing,
        },
    )
    .unwrap();
    let app = builder.build();
    if spec.logged_in {
        auth.set_session("test-session-token").await.unwrap();
        wait_slice(&app, sc_auth::SLICE_KEY, |v| v["validated"] == true).await;
        if spec.premium {
            wait_slice(&app, sc_auth::SLICE_KEY, |v| v["premium"] == true).await;
            wait_slice(&app, sc_import::SYNC_KEY, |v| v["premium"] == true).await;
        }
        wait_account(&import, "soundcloud:users:999").await;
    }
    Rig {
        app,
        import,
        auth,
        library,
        picker,
        notifier,
        vault: spec.vault,
        clock: spec.clock,
        dir,
    }
}

pub async fn wait_account(import: &Import, owner: &str) {
    timeout(Duration::from_secs(10), async {
        while import.account() != owner {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("account is {}, wanted {owner}", import.account()));
}

pub async fn save_ym_likes(rig: &Rig, token: &str) -> String {
    rig.app
        .dispatch(
            "import.start",
            serde_json::json!({ "kind": "ym_likes", "token": token }),
        )
        .await
        .unwrap();
    wait_slice(&rig.app, sc_import::STATE_KEY, |v| v["phase"] == "review").await;
    rig.app
        .dispatch("import.save", serde_json::Value::Null)
        .await
        .unwrap();
    wait_slice(&rig.app, sc_import::STATE_KEY, |v| v["phase"] == "done").await;
    slice(&rig.app, sc_import::HISTORY_KEY)[0]["id"]
        .as_str()
        .unwrap()
        .to_string()
}
