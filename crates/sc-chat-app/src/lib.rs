mod account;
mod actions;
mod args;
mod args_thread;
mod badge;
mod caps;
mod chat;
mod compose;
mod conv;
mod devices;
mod error;
mod events;
mod gate;
mod life;
mod list;
mod listen;
mod login;
mod media;
mod members;
mod message;
mod mute;
mod nav;
mod ops;
mod origins;
mod people;
mod public;
mod route;
mod rpc;
mod rpc_social;
mod rpc_thread;
mod safety;
mod search;
mod segments;
mod status;
mod thread;
mod transport;

use std::path::PathBuf;
use std::sync::Arc;

use sc_app::Builder;
use sc_auth::Auth;
use sc_chat::Clock;
use sc_chat::api::wire::RegisterDevice;
use sc_chat::channel::OckPin;
use sc_chat_runtime::Vault;
use sc_net::Net;
use sc_notify::Badge;

pub use actions::MessageActions;
pub use args::{
    ChatConvArg, ChatFilterArg, ChatMuteArg, ChatRemoveArg, ChatResetArg, ChatShowArg,
    ChatUpdateArg,
};
pub use args_thread::{
    ChatAlertArg, ChatDeleteArg, ChatDeviceArg, ChatForwardArg, ChatInviteArg, ChatInviteTokenArg,
    ChatJoinArg, ChatLogArg, ChatMemberArg, ChatMembersArg, ChatMessageArg, ChatModerateArg,
    ChatPickArg, ChatPinArg, ChatReactArg, ChatRoleArg, ChatSearchArg, ChatSeqArg, ChatSettingsArg,
    ChatTargetArg, ChatTextArg, ChatTtlArg, ChatUserArg,
};
pub use badge::ChatBadge;
pub use caps::{ChatCaps, ChatMediaCaps};
pub use chat::Chat;
pub use compose::{ChatCompose, ChatLink, ChatMention, ComposeMode, SendHint};
pub use conv::{ChatConv, ChatConvLast};
pub use devices::{ChatAlertKind, ChatDeviceAlert, ChatDevices};
pub use gate::ChatGate;
pub use list::ChatList;
pub use login::{ChatLogin, ChatLoginError, ChatLoginFailure, ChatLoginState};
pub use members::{ChatMember, ChatMembers};
pub use message::{ChatFailed, ChatFailedKind, ChatMsg, ChatMsgKind, ChatReply, ChatTick};
pub use mute::FOREVER_AFTER_MS;
pub use nav::{ChatNav, ChatView};
pub use origins::Origins;
pub use people::{ChatTyping, ChatUser};
pub use public::{ChatPublic, PublicAction};
pub use search::{ChatHit, ChatSearch, ChatSearchState};
pub use segments::ChatSegment;
pub use status::ChatState;
pub use thread::{ChatBanner, ChatLoad, ChatThread};
pub use transport::{ANSWER_MAX, NetTransport};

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
pub const MEDIA_ROUTE: &str = "chatmedia";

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
}

pub fn register(deps: Deps) -> impl FnOnce(&mut Builder) {
    move |app| {
        let chat = Chat::start(app, deps);
        app.provide(chat);
        rpc::register(app);
        app.route(MEDIA_ROUTE, route::serve);
    }
}
