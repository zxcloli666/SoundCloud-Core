mod args;
mod badge;
mod caps;
mod chat;
mod conv;
mod error;
mod events;
mod gate;
mod life;
mod list;
mod listen;
mod login;
mod media;
mod mute;
mod nav;
mod origins;
mod route;
mod rpc;
mod status;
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

pub use args::{
    ChatConvArg, ChatFilterArg, ChatMuteArg, ChatRemoveArg, ChatResetArg, ChatShowArg,
    ChatUpdateArg,
};
pub use badge::ChatBadge;
pub use caps::{ChatCaps, ChatMediaCaps};
pub use chat::Chat;
pub use conv::{ChatConv, ChatConvLast};
pub use gate::ChatGate;
pub use list::ChatList;
pub use login::{ChatLogin, ChatLoginError, ChatLoginFailure, ChatLoginState};
pub use mute::FOREVER_AFTER_MS;
pub use nav::{ChatNav, ChatView};
pub use origins::Origins;
pub use status::ChatState;
pub use transport::{ANSWER_MAX, NetTransport};

pub const STATUS_KEY: &str = "chat.status";
pub const CONFIG_KEY: &str = "chat.config";
pub const BADGE_KEY: &str = "chat.badge";
pub const LIST_KEY: &str = "chat.list";
pub const CONV_FAMILY: &str = "chat_conv:";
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
