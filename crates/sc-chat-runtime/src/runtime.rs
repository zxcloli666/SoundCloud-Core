use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Mutex, RwLock};

use sc_chat::api::wire::RegisterDevice;
use sc_chat::api::{Api, Exchange, SealedExchange};
use sc_chat::channel::Channel;
use sc_chat::{ChatConfig, ChatError, ChatResult, Clock, Events, Transport};
use tokio::runtime::Handle;
use tokio::sync::watch;

use crate::hook::Hooks;
use crate::login::{Lane, Nodes};
use crate::sent::Sent;
use crate::watch::PublicWatch;
use crate::{BeforeWipe, Core, Inner, Session, Signals, Status, StatusCell, Tap, Vault};

pub struct Parts {
    pub runtime: Handle,
    pub dir: PathBuf,
    pub device: RegisterDevice,
    pub wake: bool,
    pub public_watch: bool,
    pub clock: Arc<dyn Clock>,
    pub transport: Arc<dyn Transport>,
    pub star: Option<Arc<dyn Transport>>,
    pub channel: Option<Arc<Channel>>,
    pub exchange: Option<Arc<dyn Exchange>>,
    pub vault: Arc<dyn Vault>,
    pub events: Arc<dyn Events>,
    pub session: watch::Receiver<Option<String>>,
    pub foreground: watch::Receiver<bool>,
}

pub struct Runtime {
    pub(crate) inner: Arc<Inner>,
}

impl Runtime {
    pub fn start(parts: Parts) -> Self {
        let wake = parts.wake;
        let public_watch = parts.public_watch;
        let session = parts.session.clone();
        let foreground = parts.foreground.clone();
        let inner = Arc::new(Inner::new(parts));
        inner.spawn(inner.clone().run());
        inner.spawn(inner.clone().watch_session(session));
        inner.spawn(inner.clone().watch_foreground(foreground));
        if wake {
            inner.spawn(inner.clone().watch_wake());
        }
        if public_watch {
            inner.spawn(inner.clone().watch_public());
        }
        Self { inner }
    }

    pub fn status(&self) -> watch::Receiver<Status> {
        self.inner.status.subscribe()
    }

    pub fn observe(&self, observe: impl Fn(&Status) + Send + Sync + 'static) {
        self.inner.status.observe(Arc::new(observe));
    }

    pub fn api(&self) -> &Arc<Api> {
        &self.inner.api
    }

    pub fn core(&self) -> Option<Arc<Core>> {
        self.inner.core()
    }

    pub fn ready(&self) -> ChatResult<Arc<Core>> {
        self.inner.core().ok_or(ChatError::NotReady)
    }

    pub fn config(&self) -> Option<ChatConfig> {
        self.inner.config()
    }

    pub async fn blocking<T, F>(&self, work: F) -> ChatResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&Core) -> ChatResult<T> + Send + 'static,
    {
        self.inner.blocking(work).await
    }

    pub fn restart(&self) {
        self.inner.signals.restart();
    }

    pub fn retry_keychain(&self) {
        self.inner.retry_keychain();
    }

    pub async fn reset_keys(&self) -> ChatResult<()> {
        self.inner.reset_keys().await
    }

    pub async fn log_out(&self) -> ChatResult<()> {
        self.inner.log_out().await
    }

    pub fn kick(&self) {
        if let Some(core) = self.inner.core() {
            core.sync.kick();
        }
    }

    pub fn kick_outbox(&self) {
        if let Some(core) = self.inner.core() {
            core.sync.kick_outbox();
        }
    }

    pub fn network_changed(&self) {
        self.inner.network_changed();
    }

    pub fn before_wipe(&self, hook: Arc<dyn BeforeWipe>) {
        self.inner.hooks.add(hook);
    }

    pub fn set_blocked(&self, user_id: &str, on: bool) {
        self.inner.set_blocked(crate::calls::bare(user_id), on);
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.inner.signals.stop();
    }
}

impl Inner {
    fn new(parts: Parts) -> Self {
        let channel = parts
            .channel
            .unwrap_or_else(|| Arc::new(Channel::new(parts.clock.clone())));
        let exchange = parts.exchange.unwrap_or_else(|| {
            Arc::new(SealedExchange::new(
                channel.clone(),
                parts.transport.clone(),
            ))
        });
        let lane = Lane::new(channel.clone(), parts.clock.clone());
        let nodes = Nodes::new(parts.transport.clone(), parts.star);
        let api = Api::with_exchange(channel, parts.transport, exchange.clone());
        let status = Arc::new(StatusCell::new(crate::choose_plan(
            false,
            cfg!(windows),
            parts.vault.storage(),
            parts.vault.reset_lately(),
        )));
        let tap = Arc::new(Tap::new(
            parts.events,
            status.clone(),
            parts.clock.clone(),
            parts.runtime.clone(),
        ));
        Self {
            session: Session::stored_in(&parts.dir, parts.session),
            rt: parts.runtime,
            dir: parts.dir,
            device: parts.device,
            clock: parts.clock,
            lane,
            nodes,
            solving: AtomicUsize::new(0),
            sent: Sent::default(),
            public: PublicWatch::default(),
            api: Arc::new(api),
            exchange,
            vault: parts.vault,
            tap,
            status,
            signals: Signals::new(),
            visible: AtomicBool::new(false),
            lifecycle: tokio::sync::Mutex::new(()),
            turn: Mutex::new(None),
            hooks: Hooks::default(),
            core: RwLock::new(None),
        }
    }

    pub(crate) fn spawn(&self, work: impl Future<Output = ()> + Send + 'static) {
        let stopped = self.signals.stopped();
        self.rt.spawn(async move {
            tokio::select! {
                () = work => {}
                () = stopped => {}
            }
        });
    }

    pub(crate) fn core(&self) -> Option<Arc<Core>> {
        self.core.read().ok().and_then(|core| core.clone())
    }

    pub(crate) fn set_core(&self, core: Option<Arc<Core>>) {
        if let Ok(mut current) = self.core.write() {
            *current = core;
        }
        self.public.poke();
    }

    pub(crate) fn take_core(&self) -> Option<Arc<Core>> {
        let taken = self.core.write().ok().and_then(|mut core| core.take());
        self.public.poke();
        taken
    }

    pub(crate) fn network_changed(&self) {
        if let Some(core) = self.core() {
            core.sync.reset_network();
        }
    }
}
