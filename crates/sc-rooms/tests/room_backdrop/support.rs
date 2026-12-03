use std::sync::Arc;
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{endpoints, net};
use sc_app::{App, Config, Ports};
use sc_audio::{Engine, EngineConfig};
use sc_auth::Auth;
use sc_cache::{Bases, Deps as CacheDeps, Prefs};
use sc_chat::api::wire::RegisterDevice;
use sc_chat::crypto::Ck;
use sc_chat::store::SyncState;
use sc_chat::testkit::fixtures::device;
use sc_chat::testkit::{DEVICE, PEER, START_MS, Server, Step, TestClock};
use sc_chat::{ConversationSummary, Tier, UserRef};
use sc_chat_app::{Chat, Deps as ChatDeps, Origins};
use sc_chat_runtime::{PlainVault, Status};
use sc_notify::NoopNotifier;
use sc_player::{Pace, Parts, Player, Timing as PlayerTiming};
use sc_rooms::clock::WallClock;
use sc_rooms::{Deps as RoomsDeps, Rooms};
use sc_store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::runtime::{Handle, RuntimeFlavor};
use tokio::sync::watch;
use uuid::Uuid;

use super::helpers::until_slice;
use super::origin::ChatOrigin;
use super::ports::{MemKeys, NoOpener, NoWindow, NoopBadge, Picks};
use crate::common::fast_timing;
use crate::common::server::RoomsServer;

pub const WAIT: Duration = Duration::from_secs(30);
pub const QUOTA: u64 = 1_073_741_824;
pub const CK: [u8; 32] = [7; 32];
pub const INC: Uuid = Uuid::from_u128(0x1c);

struct ChatStop(Option<watch::Receiver<Status>>);

impl Drop for ChatStop {
    fn drop(&mut self) {
        let Some(mut status) = self.0.take() else {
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

pub struct RoomChatRig {
    pub app: App,
    pub rooms: Rooms,
    pub chat: Chat,
    pub chat_server: Arc<Server>,
    pub picks: Arc<Picks>,
    _auth: Auth,
    _engine: Engine,
    _prefs: watch::Sender<Prefs>,
    _player: Player,
    _chat_stop: ChatStop,
    pub dir: TempDir,
}

impl RoomChatRig {
    pub async fn start(
        rooms_server: &RoomsServer,
        bucket_base: String,
        seed_convs: Vec<ConversationSummary>,
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let net = net(dir.path());
        let base = &rooms_server.base;
        let api = Api::new(net.clone(), endpoints(base, base, base));
        let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current())
            .with_throttle(Duration::from_millis(20));
        let picks = Arc::new(Picks::default());
        let config = Config {
            version: "0.1.0".into(),
            data_dir: dir.path().join("data"),
            cache_dir: dir.path().join("cache"),
        };
        let ports = Ports {
            window: Arc::new(NoWindow),
            opener: Arc::new(NoOpener),
            picker: picks.clone(),
        };
        let mut builder = App::builder(config, tokio::runtime::Handle::current(), ports);
        let settings = sc_settings::register(&mut builder, &store, None).unwrap();
        sc_api::register(&mut builder, &store, &api).unwrap();
        let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
        let _link = sc_link::register(&mut builder, &store, &api, &auth, None).unwrap();
        let player = sc_player::register(
            &mut builder,
            &store,
            &api,
            PlayerTiming {
                source_retries: vec![Duration::from_millis(10)],
                top_up_delay: Duration::from_millis(50),
                resync: Duration::from_millis(100),
                taste_wait: Duration::from_secs(2),
            },
        )
        .unwrap();
        let (prefs, prefs_rx) = watch::channel(Prefs::default());
        let cache = sc_cache::register(
            &mut builder,
            CacheDeps {
                net: net.clone(),
                api: api.clone(),
                auth: auth.clone(),
                store,
                bases: Bases {
                    api: base.into(),
                    api_star: base.into(),
                    stream: base.into(),
                    stream_star: base.into(),
                    storage: base.into(),
                    storage_star: base.into(),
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
                cache,
                auth: auth.clone(),
                scrobbler: None,
                local: None,
                pace: Pace {
                    tick: Duration::from_millis(40),
                    preload_delay: Duration::from_millis(40),
                    copy_race: Duration::from_secs(60),
                    slow_load: Duration::from_secs(60),
                    seek_report: Duration::from_millis(150),
                    stuck: None,
                },
            },
        );

        let clock = Arc::new(TestClock::at(START_MS));
        clock.block_sleeps_from(1);
        let chat_server = Arc::new(Server::new(&[Tier::Direct], clock.clone()));
        let origin = ChatOrigin::start(chat_server.clone(), bucket_base).await;
        let chat_deps = ChatDeps {
            dir: dir.path().join("chat"),
            device: RegisterDevice {
                platform: "macos".into(),
                name: "macOS".into(),
                app_version: "1.0.0".into(),
                caps: Vec::new(),
            },
            vault: Arc::new(PlainVault::new(MemKeys::default())),
            clock,
            origins: Origins::fixed(&origin.base),
            ock: Some(origin.pin()),
            wake: false,
            public_watch: false,
            net,
            auth: auth.clone(),
            badge: Arc::new(NoopBadge),
            notifier: Arc::new(NoopNotifier),
            library: None,
        };
        builder = builder.module(sc_chat_app::register(chat_deps));
        let app_chat = builder.state::<Chat>().unwrap().clone();
        let chat_status = app_chat.runtime().status();
        let mut rdeps = RoomsDeps::new(api, auth.clone(), player.clone(), settings);
        rdeps.timing = fast_timing();
        rdeps.clock = WallClock::System;
        rdeps.chat = Some(app_chat.clone());
        let rooms = sc_rooms::register(&mut builder, rdeps);
        let app = builder.build();

        chat_server.json(
            "GET",
            "/chat/config",
            json!({
                "enabled": true,
                "access": "all",
                "send_paused": false,
                "hold_max_ms": 20_000,
                "server_now": START_MS,
                "incarnation": "00000000-0000-0000-0000-000000000000",
                "ock_current": 1,
                "limits": {
                    "text_max": 4096,
                    "embeds_max": 3,
                    "group_members_max": 200,
                    "devices_max": 10,
                    "envelope_max": 65_536,
                    "disappearing_ttls": [3_600],
                },
                "user_id": "101",
                "media": {
                    "uploads": true,
                    "star": true,
                    "quota": QUOTA,
                    "used": 1_024,
                    "limits": {"album_max": 10, "room_album_max": 4},
                },
            }),
        );
        let chat_for_seed = app_chat.clone();
        chat_server.on(
            "POST",
            "/chat/devices",
            Step::Run(
                Box::new(move || {
                    let core = chat_for_seed.runtime().core().unwrap();
                    core.store
                        .set_sync_state(SyncState {
                            pos: 0,
                            inc: Some(INC),
                        })
                        .unwrap();
                    core.store
                        .put_users(&[UserRef {
                            id: PEER.into(),
                            name: "Peer".into(),
                            avatar_url: None,
                            permalink: None,
                        }])
                        .unwrap();
                    core.store.put_conversations(&seed_convs).unwrap();
                    for c in &seed_convs {
                        core.store.put_ck(c.id, 1, &Ck::from_bytes(CK)).unwrap();
                    }
                }),
                Box::new(Step::Json(200, device(DEVICE, START_MS, true, true))),
            ),
        );
        chat_server.json(
            "PUT",
            "/chat/devices/me",
            device(DEVICE, START_MS, true, true),
        );

        auth.set_session("tok-host").await.unwrap();
        until_slice(&app, "chat.status", "chat ready", |s: &Value| {
            s["phase"] == "ready"
        })
        .await;

        Self {
            app,
            rooms,
            chat: app_chat,
            chat_server,
            picks,
            dir,
            _auth: auth,
            _engine: engine,
            _prefs: prefs,
            _player: player,
            _chat_stop: ChatStop(Some(chat_status)),
        }
    }
}
