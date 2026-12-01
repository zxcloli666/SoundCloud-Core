use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use sc_app::{Builder, Family, Opener, Slice};
use sc_auth::Auth;
use sc_chat::api::SealedExchange;
use sc_chat::channel::Channel;
use sc_chat::{ChatSettings, Clock, ConvId, ConversationSummary, ListFilter, Transport, UserId};
use sc_chat_media::ChatMedia;
use sc_chat_runtime::{Parts, Runtime, Status};
use sc_notify::{Badge, BadgeState};
use tokio::runtime::Handle;
use tokio::sync::{Notify, watch};
use uuid::Uuid;

use crate::badge::ChatBadge;
use crate::caps::ChatCaps;
use crate::compose::ChatCompose;
use crate::conv::ChatConv;
use crate::devices::{Alerts, ChatDevices};
use crate::events::Sink;
use crate::list::ChatList;
use crate::login::ChatLogin;
use crate::members::ChatMembers;
use crate::message::ChatMsg;
use crate::mute::Lapse;
use crate::nav::ChatNav;
use crate::people::{ChatTyping, ChatUser};
use crate::public::{ChatPublic, PublicRoom};
use crate::search::{Asked, ChatSearch};
use crate::status::ChatState;
use crate::thread::{ChatThread, Thread};
use crate::transport::NetTransport;
use crate::{
    BADGE_KEY, COMPOSE_FAMILY, CONFIG_KEY, CONV_FAMILY, DEVICES_KEY, Deps, LIST_KEY,
    MEMBERS_FAMILY, MSG_FAMILY, PUBLIC_KEY, SEARCH_KEY, SETTINGS_KEY, STATUS_KEY, THREAD_FAMILY,
    TYPING_FAMILY, USER_FAMILY, listen,
};

#[derive(Clone)]
pub struct Chat(pub(crate) Arc<Inner>);

pub(crate) struct Inner {
    pub(crate) runtime: Arc<Runtime>,
    pub(crate) media: ChatMedia,
    pub(crate) auth: Auth,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) opener: Arc<dyn Opener>,
    pub(crate) badge_port: Arc<dyn Badge>,
    pub(crate) handle: Handle,
    pub(crate) status: watch::Receiver<Status>,
    pub(crate) token: watch::Receiver<Option<String>>,
    pub(crate) foreground: watch::Sender<bool>,
    pub(crate) refresh: Arc<Notify>,
    pub(crate) slices: Slices,
    pub(crate) state: Mutex<State>,
}

pub(crate) struct Slices {
    pub(crate) status: Slice<ChatState>,
    pub(crate) config: Slice<Option<ChatCaps>>,
    pub(crate) badge: Slice<ChatBadge>,
    pub(crate) list: Slice<ChatList>,
    pub(crate) convs: Family<ChatConv>,
    pub(crate) threads: Family<ChatThread>,
    pub(crate) msgs: Family<ChatMsg>,
    pub(crate) compose: Family<ChatCompose>,
    pub(crate) typing: Family<ChatTyping>,
    pub(crate) members: Family<ChatMembers>,
    pub(crate) users: Family<ChatUser>,
    pub(crate) search: Slice<ChatSearch>,
    pub(crate) settings: Slice<Option<ChatSettings>>,
    pub(crate) devices: Slice<ChatDevices>,
    pub(crate) public: Slice<ChatPublic>,
}

pub(crate) struct State {
    pub(crate) login: ChatLogin,
    pub(crate) login_turn: u64,
    pub(crate) nav: ChatNav,
    pub(crate) focus: Option<ConvId>,
    pub(crate) solving: bool,
    pub(crate) checking: bool,
    pub(crate) checking_turn: u64,
    pub(crate) pushed: BadgeState,
    pub(crate) user: Option<UserId>,
    pub(crate) up: bool,
    pub(crate) filter: ListFilter,
    pub(crate) pages: usize,
    pub(crate) loading: bool,
    pub(crate) public: Option<ConversationSummary>,
    pub(crate) media: HashMap<Uuid, ConvId>,
    pub(crate) lapse: Option<Lapse>,
    pub(crate) threads: HashMap<ConvId, Thread>,
    pub(crate) opened: u64,
    pub(crate) search: Asked,
    pub(crate) alerts: Alerts,
    pub(crate) public_room: Option<PublicRoom>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            login: ChatLogin::default(),
            login_turn: 0,
            nav: ChatNav::default(),
            focus: None,
            solving: false,
            checking: false,
            checking_turn: 0,
            pushed: BadgeState::EMPTY,
            user: None,
            up: false,
            filter: ListFilter::All,
            pages: 1,
            loading: false,
            public: None,
            media: HashMap::new(),
            lapse: None,
            threads: HashMap::new(),
            opened: 0,
            search: Asked::default(),
            alerts: Alerts::default(),
            public_room: None,
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(lapse) = self.state().lapse.take() {
            lapse.timer.abort();
        }
    }
}

impl Chat {
    pub(crate) fn start(app: &mut Builder, deps: Deps) -> Self {
        let handle = app.runtime().clone();
        let window = app.window().get();
        let foreground = watch::Sender::new(window.visible || window.focused);
        let (sink, events) = Sink::new();
        let runtime = Arc::new(Runtime::start(parts(
            &deps,
            handle.clone(),
            sink,
            &foreground,
        )));
        let media = ChatMedia::on_runtime(&runtime, &deps.net, handle.clone(), deps.dir.clone());
        let slices = Slices {
            status: app.slice(STATUS_KEY, ChatState::default()),
            config: app.slice(CONFIG_KEY, None),
            badge: app.slice(BADGE_KEY, ChatBadge::default()),
            list: app.slice(LIST_KEY, ChatList::default()),
            convs: app.family(CONV_FAMILY),
            threads: app.family(THREAD_FAMILY),
            msgs: app.family(MSG_FAMILY),
            compose: app.family(COMPOSE_FAMILY),
            typing: app.family(TYPING_FAMILY),
            members: app.family(MEMBERS_FAMILY),
            users: app.family(USER_FAMILY),
            search: app.slice(SEARCH_KEY, ChatSearch::default()),
            settings: app.slice(SETTINGS_KEY, None),
            devices: app.slice(DEVICES_KEY, ChatDevices::default()),
            public: app.slice(PUBLIC_KEY, ChatPublic::default()),
        };
        let chat = Self(Arc::new(Inner {
            status: runtime.status(),
            runtime,
            media,
            token: deps.auth.token(),
            auth: deps.auth,
            clock: deps.clock,
            opener: app.ports().opener.clone(),
            badge_port: deps.badge,
            handle,
            foreground,
            refresh: Arc::new(Notify::new()),
            slices,
            state: Mutex::new(State::default()),
        }));
        listen::start(&chat, app.store(), app.window(), &deps.net, events);
        chat
    }

    pub fn runtime(&self) -> &Arc<Runtime> {
        &self.0.runtime
    }

    pub fn media(&self) -> &ChatMedia {
        &self.0.media
    }

    pub(crate) fn weak(&self) -> Weak<Inner> {
        Arc::downgrade(&self.0)
    }

    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        self.0.state()
    }
}

impl Inner {
    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn parts(deps: &Deps, handle: Handle, sink: Sink, foreground: &watch::Sender<bool>) -> Parts {
    let channel = Arc::new(match deps.ock {
        Some(pin) => Channel::with_pins(deps.clock.clone(), vec![pin]),
        None => Channel::new(deps.clock.clone()),
    });
    let chat = Arc::new(NetTransport::new(deps.net.clone(), &deps.origins.chat));
    let star = deps
        .origins
        .auth_star
        .as_ref()
        .map(|url| Arc::new(NetTransport::new(deps.net.clone(), url)) as Arc<dyn Transport>);
    Parts {
        runtime: handle,
        dir: deps.dir.clone(),
        device: deps.device.clone(),
        wake: deps.wake,
        public_watch: deps.public_watch,
        clock: deps.clock.clone(),
        transport: Arc::new(NetTransport::new(deps.net.clone(), &deps.origins.auth)),
        star,
        exchange: Some(Arc::new(SealedExchange::new(channel.clone(), chat))),
        channel: Some(channel),
        vault: deps.vault.clone(),
        events: Arc::new(sink),
        session: deps.auth.token(),
        foreground: foreground.subscribe(),
    }
}
