use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Server, app_builder, endpoints, net};
use sc_app::App;
use sc_audio::{Engine, EngineConfig};
use sc_cache::{Bases, Deps as CacheDeps, Prefs};
use sc_chat::api::wire::RegisterDevice;
use sc_chat::testkit::START_MS;
use sc_chat::{
    ChatConfig, ChatSettings, ChatStatus, ConversationSummary, Device, HistoryPage, LoginPoll,
    Message, ThreadSnapshot, UserCard,
};
use sc_chat_app::{Deps, Origins, register};
use sc_library::{Deps as LibraryDeps, Timing as LibraryTiming};
use sc_netcheck::NetCheckConfig;
use sc_player::Timing as PlayerTiming;
use sc_scrobble::{Endpoints as ScrobbleEndpoints, ScrobbleConfig};
use sc_sound::Parts as SoundParts;
use sc_store::Store;
use serde::Serialize;
use tokio::sync::watch;
use ts_rs::TS;

use crate::support::{Badges, HeldClock, TestVault};

#[derive(Serialize, TS)]
struct LaterChatTypes {
    config: ChatConfig,
    settings: ChatSettings,
    status: ChatStatus,
    summary: ConversationSummary,
    device: Device,
    history: HistoryPage,
    login: LoginPoll,
    message: Message,
    thread: ThreadSnapshot,
    card: UserCard,
}

async fn full_app(root: &Path) -> App {
    let closed = Server::closed().await;
    let net = net(root);
    let api = Api::new(net.clone(), endpoints(&closed, &closed, &closed));
    let store = Store::new(root.join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(20));
    let mut builder = app_builder(root);
    sc_net::register(&mut builder, &net);
    sc_api::register(&mut builder, &store, &api).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let settings = sc_settings::register(&mut builder, &store, None).unwrap();
    let (_prefs, prefs) = watch::channel(Prefs::default());
    let player = sc_player::register(&mut builder, &store, &api, PlayerTiming::default()).unwrap();
    let cache = sc_cache::register(
        &mut builder,
        CacheDeps {
            net: net.clone(),
            api: api.clone(),
            auth: auth.clone(),
            store: store.clone(),
            bases: Bases {
                api: closed.clone(),
                api_star: closed.clone(),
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
    let engine = Engine::start(EngineConfig {
        cache_dir: None,
        silent: true,
    });
    sc_sound::register(
        &mut builder,
        &store,
        SoundParts {
            player: player.clone(),
            settings: settings.clone(),
            engine,
            auth: auth.clone(),
        },
    )
    .unwrap();
    let library = sc_library::register(
        &mut builder,
        LibraryDeps {
            store: store.clone(),
            api: api.clone(),
            auth: auth.clone(),
            player: player.clone(),
            settings: settings.clone(),
            cache,
            timing: LibraryTiming::default(),
            notifier: None,
        },
    )
    .unwrap();
    sc_scrobble::register(
        &mut builder,
        net.clone(),
        &store,
        ScrobbleConfig {
            lastfm: None,
            endpoints: ScrobbleEndpoints {
                lastfm_api: closed.clone(),
                lastfm_auth_page: closed.clone(),
                listenbrainz_api: closed.clone(),
                listenbrainz_site: closed.clone(),
            },
            timing: Default::default(),
        },
    )
    .unwrap();
    sc_netcheck::register(&mut builder, net.clone(), NetCheckConfig::default());
    let chat = Deps {
        dir: root.join("chat"),
        device: RegisterDevice {
            platform: "macos".into(),
            name: "macOS".into(),
            app_version: "1.0.0".into(),
            caps: Vec::new(),
        },
        vault: Arc::new(TestVault::default()),
        clock: Arc::new(HeldClock::at(START_MS)),
        origins: Origins::edge(&closed, &closed),
        ock: None,
        wake: false,
        public_watch: false,
        net,
        auth,
        badge: Arc::new(Badges::default()),
        notifier: Arc::new(sc_notify::NoopNotifier),
        library: Some(library),
    };
    builder.family::<LaterChatTypes>("chat_later:");
    builder.module(register(chat)).build()
}

fn names(ts: &str) -> Vec<String> {
    ts.lines()
        .filter_map(|line| line.strip_prefix("export type "))
        .filter_map(|rest| rest.split_once(" = "))
        .map(|(name, _)| name.to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chat_types_export_once_beside_every_app_module() {
    let dir = tempfile::tempdir().unwrap();
    let app = full_app(dir.path()).await;
    let ts = app.typescript();

    let mut seen = BTreeSet::new();
    for name in names(&ts) {
        assert!(seen.insert(name.clone()), "duplicate TS type {name}");
    }
    for name in [
        "ChatState",
        "ChatGate",
        "ChatNav",
        "ChatView",
        "ChatCaps",
        "ChatMediaCaps",
        "ChatBadge",
        "ChatList",
        "ChatConv",
        "ChatConvLast",
        "ChatStatus",
        "ConversationSummary",
        "ResetPlan",
        "DeviceLimit",
        "ChatThread",
        "ChatLoad",
        "ChatBanner",
        "ChatMsg",
        "ChatMsgKind",
        "ChatTick",
        "ChatFailed",
        "ChatFailedKind",
        "ChatReply",
        "ChatSegment",
        "ChatCompose",
        "ComposeMode",
        "SendHint",
        "ChatMention",
        "ChatLink",
        "ChatTyping",
        "ChatUser",
        "ChatMember",
        "ChatMembers",
        "ChatSearch",
        "ChatSearchState",
        "ChatHit",
        "ChatDevices",
        "ChatDeviceAlert",
        "ChatAlertKind",
        "ChatPublic",
        "PublicAction",
        "MessageActions",
        "ChatSettings",
        "ChatSettingsPatch",
        "ReportInput",
        "Device",
        "Invite",
        "ChatSeqArg",
        "ChatDeleteArg",
        "ChatModerateArg",
        "ChatToast",
        "ChatOpened",
        "NotifyPrefs",
        "ChatUpload",
        "ChatPicture",
        "ChatPictureState",
        "ChatBackdrop",
        "ChatGallery",
        "ChatStorage",
        "ChatStored",
        "ChatStoredState",
        "ChatAttached",
        "ChatSkip",
        "ChatSkipReason",
    ] {
        assert!(seen.contains(name), "missing TS type {name}");
    }
    for name in [
        "\"chat.status\"",
        "\"chat.config\"",
        "\"chat.badge\"",
        "\"chat.list\"",
        "\"chat_conv:\"",
        "\"chat.login_begin\"",
        "\"chat.reset_keys\"",
        "\"chat.mute\"",
        "\"chat_thread:\"",
        "\"chat_msg:\"",
        "\"chat_compose:\"",
        "\"chat_typing:\"",
        "\"chat_members:\"",
        "\"chat_user:\"",
        "\"chat.search\"",
        "\"chat.settings\"",
        "\"chat.devices\"",
        "\"chat.public\"",
        "\"chat.open\"",
        "\"chat.load_before\"",
        "\"chat.jump\"",
        "\"chat.compose_text\"",
        "\"chat.compose_send\"",
        "\"chat.react\"",
        "\"chat.delete\"",
        "\"chat.retry\"",
        "\"chat.seen\"",
        "\"chat.search_more\"",
        "\"chat.member_role\"",
        "\"chat.block\"",
        "\"chat.report\"",
        "\"chat.settings_put\"",
        "\"chat.device_remove\"",
        "\"chat.public_open\"",
        "\"chat.public_moderate\"",
        "\"chat.toasts\"",
        "\"chat.notify\"",
        "\"chat.storage\"",
        "\"chat_upload:\"",
        "\"chat_media:\"",
        "\"chat_backdrop:\"",
        "\"chat_gallery:\"",
        "\"chat.attach_pick\"",
        "\"chat.attach_data\"",
        "\"chat.upload_retry\"",
        "\"chat.backdrop_hide\"",
        "\"chat.storage_delete\"",
        "\"chat.media_restore\"",
        "\"chat.gallery_more\"",
        "\"chat.toast_hold\"",
    ] {
        assert!(ts.contains(name), "missing {name}");
    }
}
