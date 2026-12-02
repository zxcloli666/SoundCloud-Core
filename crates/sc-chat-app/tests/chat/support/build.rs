use std::sync::Arc;
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Reply, Server as ApiServer, endpoints, net};
use sc_app::{App, Builder, Config, Ports};
use sc_auth::Auth;
use sc_cache::{Bases, Prefs};
use sc_chat::Tier;
use sc_chat::api::wire::RegisterDevice;
use sc_chat::testkit::{START_MS, Server, TestClock};
use sc_chat_app::{Chat, Deps, Origins, register};
use sc_chat_runtime::Status;
use sc_library::{Deps as LibraryDeps, Library, Timing as LibraryTiming};
use sc_link::testing::HeldClock as LinkClock;
use sc_store::Store;
use tokio::runtime::{Handle, RuntimeFlavor};
use tokio::sync::watch;

use super::{Alerts, Badges, HeldClock, Opened, Origin, Picks, Rig, TestVault, ports};

const USER: &str = r#"{"id":100,"urn":"soundcloud:users:100","username":"loli"}"#;
pub const TRACK_URN: &str = "soundcloud:tracks:7";
const TRACK: &str = r#"{"id":7,"urn":"soundcloud:tracks:7","title":"Night Drive","duration":185000,"permalink_url":"https://soundcloud.com/loli/night-drive","artwork_url":"https://i1.sndcdn.com/artworks-7-large.jpg","access":"playable","user":{"id":100,"urn":"soundcloud:users:100","username":"loli"}}"#;
const HANG: Duration = Duration::from_secs(3_600);

pub struct Shared {
    pub root: tempfile::TempDir,
    pub server: Arc<Server>,
    pub origin: Origin,
    pub api: ApiServer,
    pub closed: String,
    pub vault: Arc<TestVault>,
    pub clock: Arc<HeldClock>,
    pub badge: Arc<Badges>,
    pub opened: Arc<Opened>,
    pub alerts: Arc<Alerts>,
    pub picks: Arc<Picks>,
}

impl Shared {
    pub async fn new(vault: TestVault) -> Self {
        let server = Arc::new(Server::new(
            &[Tier::Direct],
            Arc::new(TestClock::at(START_MS)),
        ));
        let origin = Origin::start(server.clone()).await;
        let api = ApiServer::start(|hit| {
            if hit.path.starts_with("/me") {
                Reply::json(200, USER)
            } else if hit.path.starts_with("/resolve") {
                Reply::json(200, &format!(r#"{{"urn":"{TRACK_URN}"}}"#))
            } else if hit.path.starts_with("/tracks/") {
                Reply::json(200, TRACK)
            } else {
                Reply::json(200, "{}")
            }
        })
        .await;
        Self {
            root: tempfile::tempdir().unwrap(),
            server,
            origin,
            api,
            closed: ApiServer::closed().await,
            vault: Arc::new(vault),
            clock: Arc::new(HeldClock::at(START_MS)),
            badge: Arc::new(Badges::default()),
            opened: Arc::new(Opened::default()),
            alerts: Arc::new(Alerts::default()),
            picks: Arc::new(Picks::default()),
        }
    }
}

pub struct Stop {
    pub status: Option<watch::Receiver<Status>>,
    _prefs: Option<watch::Sender<Prefs>>,
}

impl Drop for Stop {
    fn drop(&mut self) {
        self._prefs = None;
        let Some(mut status) = self.status.take() else {
            return;
        };
        if let Ok(handle) = Handle::try_current()
            && handle.runtime_flavor() == RuntimeFlavor::MultiThread
        {
            tokio::task::block_in_place(|| {
                handle.block_on(async {
                    let _ = tokio::time::timeout(Duration::from_secs(5), async {
                        while status.changed().await.is_ok() {}
                    })
                    .await;
                });
            });
        }
    }
}

pub fn assemble(shared: Shared, public_watch: bool, with_library: bool) -> Rig {
    let root = shared.root.path();
    let closed = shared.closed.clone();
    let net = net(root);
    let api = Api::new(
        net.clone(),
        endpoints(&shared.api.base, &shared.api.base, &closed),
    );
    let store = Store::new(root.join("state"), Handle::current());
    let config = Config {
        version: "0.1.0".into(),
        data_dir: root.join("data"),
        cache_dir: root.join("cache"),
    };
    let ports = Ports {
        window: Arc::new(ports::NoWindow),
        opener: shared.opened.clone(),
        picker: shared.picks.clone(),
    };
    let mut builder = App::builder(config, Handle::current(), ports);
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let (library, prefs) = match with_library {
        true => {
            let (library, prefs) = library(&mut builder, &store, &api, &auth, &net, &closed);
            (Some(library), Some(prefs))
        }
        false => (None, None),
    };
    let deps = Deps {
        dir: root.join("chat"),
        device: RegisterDevice {
            platform: "macos".into(),
            name: "macOS".into(),
            app_version: "1.0.0".into(),
            caps: Vec::new(),
        },
        vault: shared.vault.clone(),
        clock: shared.clock.clone(),
        origins: Origins::fixed(&shared.origin.base),
        ock: Some(shared.origin.pin()),
        wake: false,
        public_watch,
        net,
        auth: auth.clone(),
        badge: shared.badge.clone(),
        notifier: shared.alerts.clone(),
        library: library.clone(),
    };
    let mut builder = builder.module(register(deps));
    let sealed = builder.state::<Chat>().unwrap().runtime().clone();
    let status = sealed.status();
    let link_clock = LinkClock::new(START_MS as u64);
    sc_link::register_with_clock(
        &mut builder,
        &store,
        &api,
        &auth,
        Some(sealed),
        Arc::new(link_clock.clone()),
    )
    .unwrap();
    Rig {
        app: builder.build(),
        auth,
        server: shared.server,
        origin: shared.origin,
        clock: shared.clock,
        link_clock,
        vault: shared.vault,
        badge: shared.badge,
        opened: shared.opened,
        alerts: shared.alerts,
        picks: shared.picks,
        library,
        api: shared.api,
        closed: shared.closed,
        stop: Stop {
            status: Some(status),
            _prefs: prefs,
        },
        root: shared.root,
    }
}

fn library(
    builder: &mut Builder,
    store: &Store,
    api: &Api,
    auth: &Auth,
    net: &sc_net::Net,
    closed: &str,
) -> (Library, watch::Sender<Prefs>) {
    let settings = sc_settings::register(builder, store, None).unwrap();
    let player = sc_player::register(
        builder,
        store,
        api,
        sc_player::Timing {
            source_retries: vec![Duration::from_millis(10)],
            top_up_delay: HANG,
            resync: Duration::from_secs(1),
            taste_wait: HANG,
        },
    )
    .unwrap();
    let (prefs, watched) = watch::channel(Prefs::default());
    let cache = sc_cache::register(
        builder,
        sc_cache::Deps {
            net: net.clone(),
            api: api.clone(),
            auth: auth.clone(),
            store: store.clone(),
            bases: Bases {
                api: closed.to_owned(),
                api_star: closed.to_owned(),
                stream: closed.to_owned(),
                stream_star: closed.to_owned(),
                storage: closed.to_owned(),
                storage_star: closed.to_owned(),
            },
            roots: None,
            transcoder: None,
            decryptor: None,
            prefs: watched,
            playing: player.playing(),
        },
    )
    .unwrap();
    let library = sc_library::register(
        builder,
        LibraryDeps {
            store: store.clone(),
            api: api.clone(),
            auth: auth.clone(),
            player,
            settings,
            cache,
            timing: LibraryTiming {
                sweep: HANG,
                recheck: HANG,
                sync_poll: HANG,
                ..LibraryTiming::default()
            },
            notifier: None,
        },
    )
    .unwrap();
    (library, prefs)
}
