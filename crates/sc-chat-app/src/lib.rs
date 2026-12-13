mod account;
mod actions;
mod album_layout;
mod args;
mod args_media;
mod args_thread;
mod attach;
mod attach_gate;
mod attach_ops;
mod avatar;
mod backdrop;
mod badge;
mod caps;
mod chat;
mod compose;
mod conv;
mod devices;
mod drop;
mod embeds;
mod embeds_tab;
mod error;
mod events;
mod gallery;
mod gallery_types;
mod gate;
mod legacy;
mod life;
mod list;
mod listen;
mod media;
mod members;
mod message;
mod mute;
mod nav;
mod notify;
mod ops;
mod origins;
mod people;
mod pictures;
mod public;
mod room_sync;
mod route;
mod rpc;
mod rpc_media;
mod rpc_social;
mod rpc_thread;
mod safety;
mod saved;
mod search;
mod segments;
mod slices;
mod status;
mod storage;
mod thread;
mod transport;
mod upload_error;
mod uploads;
mod wipe;

use std::path::PathBuf;
use std::sync::Arc;

use sc_app::Builder;
use sc_auth::Auth;
use sc_chat::Clock;
use sc_chat::api::wire::RegisterDevice;
use sc_chat::channel::OckPin;
use sc_chat_runtime::Vault;
use sc_library::Library;
use sc_net::Net;
use sc_notify::{Badge, Notifier};

pub use actions::MessageActions;
pub use album_layout::{ChatAlbumBox, ChatAlbumTile, album_layout};
pub use args::{
    ChatConvArg, ChatFilterArg, ChatMuteArg, ChatRemoveArg, ChatResetArg, ChatShowArg,
    ChatUpdateArg,
};
pub use args_media::{
    ChatBackdropArg, ChatBackdropReportArg, ChatBackdropStoredArg, ChatDropHoverArg, ChatHideArg,
    ChatHoldArg, ChatIdsArg, ChatMediaArg, ChatNotifyArg, ChatSelectArg, ChatStorageArg,
    ChatUploadArg,
};
pub use args_thread::{
    ChatAlertArg, ChatAttachEmbedArg, ChatDeleteArg, ChatDeviceArg, ChatDismissLinkArg,
    ChatForwardArg, ChatInviteArg, ChatInviteTokenArg, ChatJoinArg, ChatLogArg, ChatMemberArg,
    ChatMembersArg, ChatMessageArg, ChatModerateArg, ChatPickArg, ChatPinArg, ChatReactArg,
    ChatRemoveEmbedArg, ChatRoleArg, ChatSearchArg, ChatSeqArg, ChatSettingsArg, ChatShareEmbedArg,
    ChatShareResult, ChatTailArg, ChatTargetArg, ChatTextArg, ChatTtlArg, ChatUserArg,
};
pub use attach::{ChatAttached, ChatSkip, ChatSkipReason};
pub use attach_gate::{ChatAttachError, ChatAttachGate};
pub use backdrop::ChatBackdrop;
pub use badge::ChatBadge;
pub use caps::{ChatCaps, ChatMediaCaps};
pub use chat::Chat;
pub use compose::{ChatCompose, ChatLink, ChatMention, ComposeMode, SendHint};
pub use conv::{ChatConv, ChatConvLast};
pub use devices::{ChatAlertKind, ChatDeviceAlert, ChatDevices};
pub use drop::{ChatDrop, ChatDropLook, ChatDropNotice, ChatDropNoticeKind};
pub use embeds_tab::ChatEmbeds;
pub use gallery::{ChatGallery, ChatGalleryItem};
pub use gate::ChatGate;
pub use legacy::{ChatDock, LEGACY_PREFS, legacy_dock};
pub use list::ChatList;
pub use members::{ChatMember, ChatMembers};
pub use message::{
    ChatFailed, ChatFailedKind, ChatMsg, ChatMsgKind, ChatReply, ChatTick, ChatWebhookAuthor,
};
pub use mute::FOREVER_AFTER_MS;
pub use nav::{ChatNav, ChatView};
pub use notify::{ChatOpened, ChatToast};
pub use origins::Origins;
pub use people::{ChatTyping, ChatUser};
pub use pictures::{ChatPicture, ChatPictureState};
pub use public::{ChatPublic, ChatPublicGate, PublicAction, PublicSanction};
pub use room_sync::{RoomAttachAccess, RoomAttachGate};
pub use search::{ChatHit, ChatSearch, ChatSearchState};
pub use segments::ChatSegment;
pub use status::ChatState;
pub use storage::{ChatStorage, ChatStorageConv, ChatStorageOutcome, ChatStored, ChatStoredState};
pub use thread::{ChatBanner, ChatLoad, ChatThread};
pub use transport::{ANSWER_MAX, NetTransport};
pub use uploads::{ChatFailureAction, ChatUpload};

pub const STATUS_KEY: &str = "chat.status";
pub const CONFIG_KEY: &str = "chat.config";
pub const BADGE_KEY: &str = "chat.badge";
pub const LIST_KEY: &str = "chat.list";
pub const CONV_FAMILY: &str = "chat_conv:";
pub const THREAD_FAMILY: &str = "chat_thread:";
pub const MSG_FAMILY: &str = "chat_msg:";
pub const COMPOSE_FAMILY: &str = "chat_compose:";
pub const TYPING_FAMILY: &str = "chat_typing:";
pub const MEMBERS_FAMILY: &str = "chat_members:";
pub const USER_FAMILY: &str = "chat_user:";
pub const SEARCH_KEY: &str = "chat.search";
pub const SETTINGS_KEY: &str = "chat.settings";
pub const DEVICES_KEY: &str = "chat.devices";
pub const PUBLIC_KEY: &str = "chat.public";
pub const NOTIFY_KEY: &str = "chat.notify";
pub const TOASTS_KEY: &str = "chat.toasts";
pub const STORAGE_KEY: &str = "chat.storage";
pub const UPLOAD_FAMILY: &str = "chat_upload:";
pub const MEDIA_FAMILY: &str = "chat_media:";
pub const BACKDROP_FAMILY: &str = "chat_backdrop:";
pub const GALLERY_FAMILY: &str = "chat_gallery:";
pub const EMBEDS_FAMILY: &str = "chat_embeds:";
pub const DROP_KEY: &str = "chat.drop";
pub const DROP_EVENT: &str = "chat.drop_notice";
pub const OPEN_EVENT: &str = "chat.open";
pub const MEDIA_ROUTE: &str = "chatmedia";
pub const ATTACH_MAX_BYTES: usize = 48 * 1024 * 1024;

pub struct Deps {
    pub dir: PathBuf,
    pub device: RegisterDevice,
    pub vault: Arc<dyn Vault>,
    pub clock: Arc<dyn Clock>,
    pub origins: Origins,
    pub ock: Option<OckPin>,
    pub wake: bool,
    pub public_watch: bool,
    pub net: Net,
    pub auth: Auth,
    pub badge: Arc<dyn Badge>,
    pub notifier: Arc<dyn Notifier>,
    pub library: Option<Library>,
}

pub fn register(deps: Deps) -> impl FnOnce(&mut Builder) {
    move |app| {
        let chat = Chat::start(app, deps);
        app.provide(chat);
        rpc::register(app);
        app.route(MEDIA_ROUTE, route::serve);
    }
}
