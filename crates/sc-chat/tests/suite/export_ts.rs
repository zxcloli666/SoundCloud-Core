use std::collections::BTreeSet;
use std::fs;
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Server, app_builder, endpoints, net};
use sc_app::App;
use sc_audio::{Engine, EngineConfig};
use sc_cache::{Bases, Deps as CacheDeps, Prefs};
use sc_chat::{
    Access, AttachmentKind, AvatarChange, BackdropChange, BackdropReport, ChatConfig, ChatError,
    ChatLimits, ChatPhase, ChatRequest, ChatSettings, ChatStatus, ConversationBackdrop,
    ConversationKind, ConversationMarks, ConversationPage, ConversationPatch, ConversationSummary,
    CreateConversation, DeleteScope, DeliveryState, Device, DeviceActions, DeviceAddedEvent,
    DeviceStatus, DmPolicy, Embed, EmbedHit, EmbedKind, EmbedPage, EmbedTrack, EmbedsQuery,
    Forwarded, GoneEvent, GoneMessage, HistoryGate, HistoryPage, HistoryQuery, Invite,
    InviteOptions, KeyStorage, LinkClaimed, LinkCreated, LinkMode, LinkPoll, LinkState, ListFilter,
    ListQuery, LoginBegin, LoginPoll, LoginState, LoginStep, LoginTarget, MediaConfig, MediaKind,
    MediaLimits, MediaUploadView, MediaUploadsEvent, Member, MemberRole, MemberState, Message,
    MessageAttachment, MessageBody, MessageClass, MessagePreview, MessageRef, MessageTarget,
    MessagesEvent, MessagesOrigin, MetaPatch, MineOrder, MineQuery, ModeratorMute, Mute, MyPatch,
    Newcomer, NotifyLevel, NotifyPrefs, PeerMark, Presence, PreviewKind, PreviewMode, PublicOpened,
    ReactionGroup, ReportInput, ReportReason, RichText, RoomBackdrop, RoomCover, RoomImages,
    RoomInvite, RoomModeration, RoomPreview, RoomSettingsPatch, SearchHit, SearchQuery, SendInput,
    SettingsPatch, Span, SpanKind, SyncEvent, SystemEvent, SystemKind, ThreadSnapshot, Tier,
    TypingEvent, UploadObject, UploadState, UserCard, UserRef, WebhookAuthor,
};
use sc_library::{Deps as LibraryDeps, Timing as LibraryTiming};
use sc_net::{
    EdgeConfig, Fail, FetchRequest, Head, HealthSummary, PathEvent, Route, Tier as NetTier,
};
use sc_netcheck::NetCheckConfig;
use sc_player::Timing as PlayerTiming;
use sc_scrobble::{Endpoints as ScrobbleEndpoints, ScrobbleConfig};
use sc_sound_app::Parts as SoundParts;
use sc_store::Store;
use serde::Serialize;
use tokio::sync::watch;
use ts_rs::TS;

#[derive(Serialize, TS)]
struct NetContracts {
    edge: EdgeConfig,
    fail: Fail,
    fetch_request: FetchRequest,
    head: Head,
    health: HealthSummary,
    path_event: PathEvent,
    route: Route,
    tier: NetTier,
}

#[derive(Serialize, TS)]
struct ChatContracts {
    access: Access,
    attachment_kind: AttachmentKind,
    avatar_change: AvatarChange,
    backdrop_change: BackdropChange,
    backdrop_report: BackdropReport,
    chat_config: ChatConfig,
    chat_error: ChatError,
    chat_limits: ChatLimits,
    chat_phase: ChatPhase,
    chat_request: ChatRequest,
    chat_settings: ChatSettings,
    chat_status: ChatStatus,
    conversation_backdrop: ConversationBackdrop,
    conversation_kind: ConversationKind,
    conversation_marks: ConversationMarks,
    conversation_page: ConversationPage,
    conversation_patch: ConversationPatch,
    conversation_summary: ConversationSummary,
    create_conversation: CreateConversation,
    delete_scope: DeleteScope,
    delivery_state: DeliveryState,
    device: Device,
    device_actions: DeviceActions,
    device_added_event: DeviceAddedEvent,
    device_status: DeviceStatus,
    dm_policy: DmPolicy,
    embed: Embed,
    embed_hit: EmbedHit,
    embed_kind: EmbedKind,
    embed_page: EmbedPage,
    embed_track: EmbedTrack,
    embeds_query: EmbedsQuery,
    forwarded: Forwarded,
    gone_event: GoneEvent,
    gone_message: GoneMessage,
    history_gate: HistoryGate,
    history_page: HistoryPage,
    history_query: HistoryQuery,
    invite: Invite,
    invite_options: InviteOptions,
    key_storage: KeyStorage,
    link_claimed: LinkClaimed,
    link_created: LinkCreated,
    link_mode: LinkMode,
    link_poll: LinkPoll,
    link_state: LinkState,
    list_filter: ListFilter,
    list_query: ListQuery,
    login_begin: LoginBegin,
    login_poll: LoginPoll,
    login_state: LoginState,
    login_step: LoginStep,
    login_target: LoginTarget,
    media_config: MediaConfig,
    media_kind: MediaKind,
    media_limits: MediaLimits,
    media_upload_view: MediaUploadView,
    media_uploads_event: MediaUploadsEvent,
    member: Member,
    member_role: MemberRole,
    member_state: MemberState,
    message: Message,
    message_attachment: MessageAttachment,
    message_body: MessageBody,
    message_class: MessageClass,
    message_preview: MessagePreview,
    message_ref: MessageRef,
    message_target: MessageTarget,
    messages_event: MessagesEvent,
    messages_origin: MessagesOrigin,
    meta_patch: MetaPatch,
    mine_order: MineOrder,
    mine_query: MineQuery,
    moderator_mute: ModeratorMute,
    mute: Mute,
    my_patch: MyPatch,
    newcomer: Newcomer,
    notify_level: NotifyLevel,
    notify_prefs: NotifyPrefs,
    peer_mark: PeerMark,
    presence: Presence,
    preview_kind: PreviewKind,
    preview_mode: PreviewMode,
    public_opened: PublicOpened,
    reaction_group: ReactionGroup,
    report_input: ReportInput,
    report_reason: ReportReason,
    rich_text: RichText,
    room_backdrop: RoomBackdrop,
    room_cover: RoomCover,
    room_images: RoomImages,
    room_invite: RoomInvite,
    room_moderation: RoomModeration,
    room_preview: RoomPreview,
    room_settings_patch: RoomSettingsPatch,
    search_hit: SearchHit,
    search_query: SearchQuery,
    send_input: SendInput,
    settings_patch: SettingsPatch,
    span: Span,
    span_kind: SpanKind,
    sync_event: SyncEvent,
    system_event: SystemEvent,
    system_kind: SystemKind,
    thread_snapshot: ThreadSnapshot,
    tier: Tier,
    typing_event: TypingEvent,
    upload_object: UploadObject,
    upload_state: UploadState,
    user_card: UserCard,
    user_ref: UserRef,
    webhook_author: WebhookAuthor,
}

async fn full_app(root: &std::path::Path) -> App {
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
    let (_prefs_tx, prefs) = watch::channel(Prefs::default());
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
    sc_sound_app::register(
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
    sc_library::register(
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
                listenbrainz_site: closed,
            },
            timing: Default::default(),
        },
    )
    .unwrap();
    sc_netcheck::register(&mut builder, net, NetCheckConfig::default());
    builder.family::<NetContracts>("net_contract:");
    builder.family::<ChatContracts>("chat_contract:");
    builder.build()
}

fn parse_exported_types(ts: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut current: Option<(String, String)> = None;
    for line in ts.lines() {
        if let Some(rest) = line.strip_prefix("export type ") {
            assert!(current.is_none(), "unterminated declaration before: {line}");
            let (name, body) = rest
                .split_once(" = ")
                .unwrap_or_else(|| panic!("bad export type line: {line}"));
            assert!(
                !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
                "invalid TS identifier: {name}"
            );
            if is_complete(body) {
                out.push((name.to_owned(), body.to_owned()));
            } else {
                current = Some((name.to_owned(), body.to_owned()));
            }
        } else if let Some((name, mut body)) = current.take() {
            body.push('\n');
            body.push_str(line);
            if is_complete(&body) {
                out.push((name, body));
            } else {
                current = Some((name, body));
            }
        } else {
            assert!(
                line.is_empty(),
                "unexpected line outside export type declaration: {line}"
            );
        }
    }
    assert!(current.is_none(), "unterminated export type at EOF");
    out
}

fn delimiter_balance(body: &str) -> Option<(i32, i32, i32, bool)> {
    let mut braces = 0i32;
    let mut parens = 0i32;
    let mut brackets = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for ch in body.chars() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => braces += 1,
            '}' => braces -= 1,
            '(' => parens += 1,
            ')' => parens -= 1,
            '[' => brackets += 1,
            ']' => brackets -= 1,
            _ => {}
        }
        if braces < 0 || parens < 0 || brackets < 0 {
            return None;
        }
    }
    Some((braces, parens, brackets, in_string))
}

fn is_complete(body: &str) -> bool {
    body.ends_with(';') && delimiter_balance(body) == Some((0, 0, 0, false))
}

fn assert_balanced(name: &str, body: &str) {
    assert!(
        is_complete(body),
        "malformed TS declaration for {name}: {body}"
    );
}

#[tokio::test]
async fn chat_contracts_export_cleanly_with_all_app_modules() {
    let dir = tempfile::tempdir().unwrap();
    let app = full_app(dir.path()).await;
    let out_dir = dir.path().join("ts");
    let path = app.write_typescript(&out_dir).unwrap();
    let ts = fs::read_to_string(&path).unwrap();
    assert_eq!(ts, app.typescript());

    let decls = parse_exported_types(&ts);
    let mut names = BTreeSet::new();
    for (name, body) in &decls {
        assert!(names.insert(name.as_str()), "duplicate TS type {name}");
        assert_balanced(name, body);
    }

    for existing in [
        "AppInfo",
        "Tier",
        "SettingsPatch",
        "AuthSession",
        "Hosts",
        "Track",
        "User",
        "Settings",
        "PlayerNow",
        "SoundEq",
        "NetCheckState",
        "ScrobbleStatus",
        "Saved",
        "ListView",
        "Methods",
        "Slices",
        "Families",
        "Events",
    ] {
        assert!(names.contains(existing), "missing existing type {existing}");
    }

    for chat in [
        "ChatAccess",
        "AttachmentKind",
        "AvatarChange",
        "BackdropChange",
        "BackdropReport",
        "ChatConfig",
        "ChatError",
        "ChatLimits",
        "ChatPhase",
        "ChatRequest",
        "ChatSettings",
        "ChatSettingsPatch",
        "ChatStatus",
        "ChatTier",
        "ConversationBackdrop",
        "ConversationKind",
        "ConversationMarks",
        "ConversationPage",
        "ConversationPatch",
        "ConversationSummary",
        "CreateConversation",
        "DeleteScope",
        "DeliveryState",
        "Device",
        "DeviceActions",
        "DeviceAddedEvent",
        "DeviceStatus",
        "DmPolicy",
        "Embed",
        "EmbedHit",
        "EmbedKind",
        "EmbedPage",
        "EmbedTrack",
        "EmbedsQuery",
        "Forwarded",
        "GoneEvent",
        "GoneMessage",
        "HistoryGate",
        "HistoryPage",
        "HistoryQuery",
        "Invite",
        "InviteOptions",
        "KeyStorage",
        "LinkClaimed",
        "LinkCreated",
        "LinkMode",
        "LinkPoll",
        "LinkState",
        "ListFilter",
        "ListQuery",
        "LoginBegin",
        "LoginPoll",
        "LoginState",
        "LoginStep",
        "LoginTarget",
        "MediaConfig",
        "MediaKind",
        "MediaLimits",
        "MediaUploadView",
        "MediaUploadsEvent",
        "Member",
        "MemberRole",
        "MemberState",
        "Message",
        "MessageAttachment",
        "MessageBody",
        "MessageClass",
        "MessagePreview",
        "MessageRef",
        "MessageTarget",
        "MessagesEvent",
        "MessagesOrigin",
        "MetaPatch",
        "MineOrder",
        "MineQuery",
        "ModeratorMute",
        "Mute",
        "MyPatch",
        "Newcomer",
        "NotifyLevel",
        "NotifyPrefs",
        "PeerMark",
        "Presence",
        "PreviewKind",
        "PreviewMode",
        "PublicOpened",
        "ReactionGroup",
        "ReportInput",
        "ReportReason",
        "RichText",
        "RoomBackdrop",
        "RoomCover",
        "RoomImages",
        "RoomInvite",
        "RoomModeration",
        "RoomPreview",
        "RoomSettingsPatch",
        "SearchHit",
        "SearchQuery",
        "SendInput",
        "Span",
        "SpanKind",
        "SyncEvent",
        "SystemEvent",
        "SystemKind",
        "ThreadSnapshot",
        "TypingEvent",
        "UploadObject",
        "UploadState",
        "UserCard",
        "UserRef",
        "WebhookAuthor",
    ] {
        assert!(names.contains(chat), "missing chat type {chat}");
    }

    let decl_of = |target: &str| -> &str {
        decls
            .iter()
            .find(|(name, _)| name == target)
            .map(|(_, body)| body.as_str())
            .unwrap_or_else(|| panic!("missing decl {target}"))
    };

    assert_eq!(decl_of("ChatTier"), "\"direct\" | \"relay\" | \"pro\";");
    assert_eq!(decl_of("ChatAccess"), "\"beta\" | \"all\";");
    assert!(decl_of("ChatSettingsPatch").contains("dm_policy: DmPolicy | null"));
    assert!(decl_of("ChatSettingsPatch").contains("presence_share: boolean | null"));
    assert!(decl_of("ChatStatus").contains("tier: ChatTier | null"));
    assert!(decl_of("ChatStatus").contains("key_storage: KeyStorage"));
    assert!(decl_of("ChatConfig").contains("access: ChatAccess"));
    assert!(decl_of("Device").contains("tier: ChatTier"));
    assert!(decl_of("ConversationKind").contains("\"self\""));
    assert!(decl_of("ConversationKind").contains("\"unknown\""));
    assert!(decl_of("ChatError").contains("\"code\": \"slow_mode\""));
    assert!(decl_of("ChatError").contains("retry_ms: number"));
    assert!(decl_of("ChatError").contains("server_now: number"));
    assert!(decl_of("ChatError").contains("ids: Array<string>"));
    assert!(decl_of("RoomBackdrop").contains("\"kind\": \"image\""));
    assert!(decl_of("RoomBackdrop").contains("media_id: string"));
    assert!(decl_of("RoomSettingsPatch").contains("cover?: RoomCover | null"));
    assert!(decl_of("RoomSettingsPatch").contains("room_images?: RoomImages"));
    assert!(decl_of("RoomSettingsPatch").contains("backdrop?: RoomBackdrop | null"));
    assert!(decl_of("MessageBody").contains("\"type\": \"text\""));
    assert!(decl_of("MessageBody").contains("\"type\": \"system\""));
    assert!(decl_of("Mute").contains("\"kind\": \"until\""));
    assert!(decl_of("AvatarChange").contains("upload_id: string"));
    assert!(decl_of("BackdropChange").contains("upload_id: string"));
    assert!(decl_of("Message").contains("conversation_id: string"));
    assert!(decl_of("Message").contains("client_id: string"));
    assert!(decl_of("Message").contains("ts: number"));
    assert!(!ts.contains("bigint"), "unexpected bigint in TS output");

    if let Ok(dir) = std::env::var("SC_TS_OUT") {
        let written = app.write_typescript(dir.as_ref()).unwrap();
        println!("wrote {}", written.display());
    }
}
