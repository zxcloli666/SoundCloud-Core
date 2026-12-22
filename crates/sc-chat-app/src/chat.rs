use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use sc_app::{Builder, FilePicker, Slice, Store, WindowState};
use sc_chat::{
    Clock, ConvId, ConversationSummary, Embed, ListFilter, MessageAttachment, UserId, UserRef,
};
use sc_chat_media::ChatMedia;
use sc_chat_runtime::{Runtime, Status};
use sc_library::Library;
use sc_notify::{Badge, BadgeState, Notifier};
use tokio::runtime::Handle;
use tokio::sync::{Notify, broadcast, watch};
use uuid::Uuid;

use crate::backdrop::Backdrops;
use crate::devices::Alerts;
use crate::drop::ChatDrop;
use crate::embeds_tab::EmbedTab;
use crate::events::Sink;
use crate::gallery::Gallery;
use crate::mute::Lapse;
use crate::nav::ChatNav;
use crate::notify::Notes;
use crate::origins::runtime_parts;
use crate::public::{ChatPublicGate, PublicRoom};
use crate::room_sync::RoomAttachGate;
use crate::search::Asked;
use crate::slices::Slices;
use crate::storage::Shelf;
use crate::thread::Thread;
use crate::uploads::ChatUpload;
use crate::wipe::Wipe;
use crate::{Deps, legacy, listen, notify};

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
    pub(crate) drawing: watch::Receiver<bool>,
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

pub(crate) struct State {
    pub(crate) nav: ChatNav,
    pub(crate) focus: Option<ConvId>,
    pub(crate) tail: Option<ConvId>,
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
    pub(crate) star: Option<ConversationSummary>,
    pub(crate) media: HashMap<Uuid, ConvId>,
    pub(crate) lapse: Option<Lapse>,
    pub(crate) threads: HashMap<ConvId, Thread>,
    pub(crate) opened: u64,
    pub(crate) search: Asked,
    pub(crate) alerts: Alerts,
    pub(crate) public_room: Option<PublicRoom>,
    pub(crate) public_gate: Option<ChatPublicGate>,
    pub(crate) notes: Notes,
    pub(crate) backdrops: Backdrops,
    pub(crate) shelf: Shelf,
    pub(crate) galleries: HashMap<ConvId, Gallery>,
    pub(crate) embed_tabs: HashMap<ConvId, EmbedTab>,
    pub(crate) pictures: HashMap<Uuid, (ConvId, MessageAttachment)>,
    pub(crate) picture_revs: HashMap<Uuid, u32>,
    pub(crate) uploads: HashMap<Uuid, ChatUpload>,
    pub(crate) posted_albums: HashSet<Uuid>,
    pub(crate) embeds: HashMap<String, Option<Embed>>,
    pub(crate) room_gates: HashMap<ConvId, RoomAttachGate>,
    pub(crate) room_mods: HashSet<ConvId>,
    pub(crate) room_hosts: HashSet<ConvId>,
    pub(crate) known_users: HashMap<UserId, (UserRef, bool)>,
    pub(crate) drop: ChatDrop,
}

impl State {
    fn new(notes: Notes, backdrops: Backdrops, alerts: Alerts) -> Self {
        Self {
            nav: ChatNav::default(),
            focus: None,
            tail: None,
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
            star: None,
            media: HashMap::new(),
            lapse: None,
            threads: HashMap::new(),
            opened: 0,
            search: Asked::default(),
            alerts,
            public_room: None,
            public_gate: None,
            notes,
            backdrops,
            shelf: Shelf::default(),
            galleries: HashMap::new(),
            embed_tabs: HashMap::new(),
            pictures: HashMap::new(),
            picture_revs: HashMap::new(),
            uploads: HashMap::new(),
            posted_albums: HashSet::new(),
            embeds: HashMap::new(),
            room_gates: HashMap::new(),
            room_mods: HashSet::new(),
            room_hosts: HashSet::new(),
            known_users: HashMap::new(),
            drop: ChatDrop::default(),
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
        let runtime = Arc::new(Runtime::start(runtime_parts(
            &deps,
            handle.clone(),
            sink,
            &foreground,
        )));
        let wire = deps.origins.media_wire(&deps.net);
        let media = ChatMedia::on_wire(&runtime, wire, handle.clone(), deps.dir.clone());
        let slices = Slices::register(app);
        let now = deps.clock.now_ms();
        let data_dir = app.config().data_dir.clone();
        let prefs = notify::prefs::read(&deps.dir);
        if slices.notify.read(|cur| *cur != prefs) {
            slices.notify.set(prefs);
        }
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
            drawing: app.watch_drawing(),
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

    pub(crate) fn drawing(&self) -> bool {
        *self.0.drawing.borrow()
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
