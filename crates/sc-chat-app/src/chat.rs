use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use sc_app::{Builder, Event, Family, FilePicker, Slice, Store, WindowState};
use sc_chat::api::SealedExchange;
use sc_chat::channel::Channel;
use sc_chat::{
    ChatSettings, Clock, ConvId, ConversationSummary, Embed, ListFilter, NotifyPrefs, Transport,
    UserId,
};
use sc_chat_media::ChatMedia;
use sc_chat_runtime::{Parts, Runtime, Status};
use sc_library::Library;
use sc_notify::{Badge, BadgeState, Notifier};
use tokio::runtime::Handle;
use tokio::sync::{Notify, broadcast, watch};
use uuid::Uuid;

use crate::backdrop::{Backdrops, ChatBackdrop};
use crate::badge::ChatBadge;
use crate::caps::ChatCaps;
use crate::compose::ChatCompose;
use crate::conv::ChatConv;
use crate::devices::{Alerts, ChatDevices};
use crate::events::Sink;
use crate::gallery::{ChatGallery, Gallery};
use crate::list::ChatList;
use crate::members::ChatMembers;
use crate::message::ChatMsg;
use crate::mute::Lapse;
use crate::nav::ChatNav;
use crate::notify::{ChatOpened, ChatToast, Notes};
use crate::people::{ChatTyping, ChatUser};
use crate::pictures::ChatPicture;
use crate::public::{ChatPublic, PublicRoom};
use crate::search::{Asked, ChatSearch};
use crate::status::ChatState;
use crate::storage::{ChatStorage, Shelf};
use crate::thread::{ChatThread, Thread};
use crate::transport::NetTransport;
use crate::uploads::ChatUpload;
use crate::wipe::Wipe;
use crate::{
    BACKDROP_FAMILY, BADGE_KEY, COMPOSE_FAMILY, CONFIG_KEY, CONV_FAMILY, DEVICES_KEY, Deps,
    GALLERY_FAMILY, LIST_KEY, MEDIA_FAMILY, MEMBERS_FAMILY, MSG_FAMILY, NOTIFY_KEY, OPEN_EVENT,
    PUBLIC_KEY, SEARCH_KEY, SETTINGS_KEY, STATUS_KEY, STORAGE_KEY, THREAD_FAMILY, TOASTS_KEY,
    TYPING_FAMILY, UPLOAD_FAMILY, USER_FAMILY, legacy, listen, notify,
};

#[derive(Clone)]
pub struct Chat(pub(crate) Arc<Inner>);

pub(crate) struct Inner {
    pub(crate) runtime: Arc<Runtime>,
    pub(crate) media: ChatMedia,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) badge_port: Arc<dyn Badge>,
    pub(crate) handle: Handle,
    pub(crate) status: watch::Receiver<Status>,
    pub(crate) token: watch::Receiver<Option<String>>,
    pub(crate) foreground: watch::Sender<bool>,
    pub(crate) refresh: Arc<Notify>,
    pub(crate) dir: PathBuf,
    pub(crate) notifier: Arc<dyn Notifier>,
    pub(crate) picker: Arc<dyn FilePicker>,
    pub(crate) library: Option<Library>,
    pub(crate) store: Store,
    pub(crate) window: Slice<WindowState>,
    pub(crate) attaching: tokio::sync::Mutex<()>,
    pub(crate) slices: Slices,
    pub(crate) core_events: broadcast::Sender<sc_chat::CoreEvent>,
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
    pub(crate) notify: Slice<NotifyPrefs>,
    pub(crate) toasts: Slice<Vec<ChatToast>>,
    pub(crate) uploads: Family<ChatUpload>,
    pub(crate) pictures: Family<ChatPicture>,
    pub(crate) backdrops: Family<ChatBackdrop>,
    pub(crate) galleries: Family<ChatGallery>,
    pub(crate) storage: Slice<ChatStorage>,
    pub(crate) opened: Event<ChatOpened>,
}

pub(crate) struct State {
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
    pub(crate) notes: Notes,
    pub(crate) backdrops: Backdrops,
    pub(crate) shelf: Shelf,
    pub(crate) galleries: HashMap<ConvId, Gallery>,
    pub(crate) pictures: HashMap<Uuid, ConvId>,
    pub(crate) embeds: HashMap<String, Option<Embed>>,
}

impl State {
    fn new(notes: Notes, backdrops: Backdrops, alerts: Alerts) -> Self {
        Self {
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
            alerts,
            public_room: None,
            notes,
            backdrops,
            shelf: Shelf::default(),
            galleries: HashMap::new(),
            pictures: HashMap::new(),
            embeds: HashMap::new(),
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
        let wire = deps.origins.media_wire(&deps.net);
        let media = ChatMedia::on_wire(&runtime, wire, handle.clone(), deps.dir.clone());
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
            notify: app.slice(NOTIFY_KEY, NotifyPrefs::default()),
            toasts: app.slice(TOASTS_KEY, Vec::new()),
            uploads: app.family(UPLOAD_FAMILY),
            pictures: app.family(MEDIA_FAMILY),
            backdrops: app.family(BACKDROP_FAMILY),
            galleries: app.family(GALLERY_FAMILY),
            storage: app.slice(STORAGE_KEY, ChatStorage::default()),
            opened: app.event(OPEN_EVENT),
        };
        let now = deps.clock.now_ms();
        let data_dir = app.config().data_dir.clone();
        let prefs = notify::prefs::read(&deps.dir);
        slices.notify.set(prefs);
        let mut notes = Notes::new(deps.clock.clone(), prefs);
        notes.focused = window.focused;
        let backdrops = Backdrops {
            hidden: legacy::hidden(&deps.dir, &data_dir, now).hidden,
            ..Backdrops::default()
        };
        let mut alerts = Alerts::default();
        alerts.quiet = legacy::quiet(&deps.dir, &data_dir, now);
        let chat = Self(Arc::new(Inner {
            status: runtime.status(),
            runtime,
            media,
            token: deps.auth.token(),
            clock: deps.clock,
            badge_port: deps.badge,
            handle,
            foreground,
            refresh: Arc::new(Notify::new()),
            dir: deps.dir,
            notifier: deps.notifier,
            picker: app.ports().picker.clone(),
            library: deps.library,
            store: app.store().clone(),
            window: app.window().clone(),
            attaching: tokio::sync::Mutex::new(()),
            slices,
            core_events: broadcast::Sender::new(128),
            state: Mutex::new(State::new(notes, backdrops, alerts)),
        }));
        chat.0.runtime.before_wipe(Arc::new(Wipe(chat.weak())));
        let weak = chat.weak();
        chat.0.notifier.on_click(Arc::new(move |id: &str| {
            if let Some(inner) = weak.upgrade() {
                Chat(inner).alert_clicked(id);
            }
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

    pub fn subscribe_core(&self) -> broadcast::Receiver<sc_chat::CoreEvent> {
        self.0.core_events.subscribe()
    }

    pub fn refresh_rooms(&self) {
        self.0.refresh.notify_one();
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
