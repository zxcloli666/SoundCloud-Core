use std::any::{Any, TypeId};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;

use sc_rpc::{Raw, Router, RpcError, is_name, is_segment};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::runtime::Handle;
use tokio::sync::watch;
use ts_rs::TS;

use crate::app::App;
use crate::builtin::{self, WindowState};
use crate::event::Event;
use crate::family::Family;
use crate::ports::Ports;
use crate::route::{Handler, Request, Response};
use crate::slice::Slice;
use crate::store::Store;
use crate::stream::Stream;
use crate::surfaces::Surfaces;

const BUS_CAPACITY: usize = 4096;

#[derive(Debug, Clone)]
pub struct Config {
    pub version: String,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
}

pub struct Builder {
    pub(crate) config: Config,
    pub(crate) runtime: Handle,
    pub(crate) ports: Ports,
    pub(crate) store: Store,
    pub(crate) router: Router<App>,
    pub(crate) routes: HashMap<String, Handler>,
    pub(crate) states: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
    pub(crate) window: Slice<WindowState>,
    pub(crate) surfaces: Surfaces,
    pub(crate) shares: HashSet<String>,
    pub(crate) streams: HashMap<String, Stream>,
}

impl Builder {
    pub(crate) fn new(config: Config, runtime: Handle, ports: Ports) -> Self {
        let store = Store::new(BUS_CAPACITY);
        let mut router = Router::new();
        let window = builtin::window_slice(&mut router, &store);
        let builder = Self {
            config,
            runtime,
            ports,
            store,
            router,
            routes: HashMap::new(),
            states: HashMap::new(),
            window,
            surfaces: Surfaces::new(),
            shares: HashSet::new(),
            streams: HashMap::new(),
        };
        builder.module(builtin::register)
    }

    pub fn module(mut self, register: impl FnOnce(&mut Builder)) -> Self {
        register(&mut self);
        self
    }

    pub fn method<A, O, F, Fut>(&mut self, name: &str, handler: F) -> &mut Self
    where
        A: DeserializeOwned + TS + 'static,
        O: Serialize + TS + 'static,
        F: Fn(App, A) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<O, RpcError>> + Send + 'static,
    {
        self.router.method(name, handler);
        self
    }

    pub fn method_bytes<O, F, Fut>(
        &mut self,
        name: &str,
        limit: usize,
        headers: &[&str],
        handler: F,
    ) -> &mut Self
    where
        O: Serialize + TS + 'static,
        F: Fn(App, Raw) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<O, RpcError>> + Send + 'static,
    {
        self.router.method_bytes(name, limit, headers, handler);
        self
    }

    pub fn route<F, Fut>(&mut self, prefix: &str, handler: F) -> &mut Self
    where
        F: Fn(App, Request) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Response> + Send + 'static,
    {
        assert!(is_segment(prefix), "bad route prefix {prefix}");
        assert!(
            !self.routes.contains_key(prefix),
            "route {prefix} registered twice"
        );
        let handler: Handler = Box::new(move |app, request| Box::pin(handler(app, request)));
        self.routes.insert(prefix.to_owned(), handler);
        self
    }

    pub fn slice<T: Serialize + TS + 'static>(&mut self, key: &str, initial: T) -> Slice<T> {
        self.router.slice::<T>(key);
        Slice::new(key, initial, self.store.clone())
    }

    pub fn family<T: Serialize + TS + 'static>(&mut self, prefix: &str) -> Family<T> {
        self.router.family::<T>(prefix);
        Family::new(prefix, self.store.clone())
    }

    pub fn event<T: Serialize + TS + 'static>(&mut self, name: &str) -> Event<T> {
        self.router.event::<T>(name);
        Event::new(name, self.store.bus().clone())
    }

    pub fn stream(&mut self, name: &str) -> Stream {
        assert!(is_name(name), "bad stream name {name}");
        assert!(
            !self.router.knows(name)
                && !self.routes.contains_key(name)
                && !self.streams.contains_key(name),
            "stream {name} registered twice"
        );
        let stream = Stream::new(name);
        self.streams.insert(name.to_owned(), stream.clone());
        stream
    }

    pub fn share(&mut self, name: &str) -> &mut Self {
        assert!(
            self.router.knows(name)
                || self.routes.contains_key(name)
                || self.streams.contains_key(name),
            "{name} is shared before it is registered"
        );
        self.shares.insert(name.to_owned());
        self
    }

    pub fn provide<T: Send + Sync + 'static>(&mut self, state: T) -> &mut Self {
        let old = self.states.insert(TypeId::of::<T>(), Box::new(state));
        assert!(
            old.is_none(),
            "{} provided twice",
            std::any::type_name::<T>()
        );
        self
    }

    pub fn state<T: Send + Sync + 'static>(&self) -> Option<&T> {
        self.states
            .get(&TypeId::of::<T>())
            .and_then(|state| state.downcast_ref())
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn runtime(&self) -> &Handle {
        &self.runtime
    }

    pub fn ports(&self) -> &Ports {
        &self.ports
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn window(&self) -> &Slice<WindowState> {
        &self.window
    }

    pub fn set_surface(&self, id: &str, visible: bool) {
        self.surfaces.set_native(id, visible);
    }

    pub fn drawing(&self) -> bool {
        self.surfaces.drawing()
    }

    pub fn watch_drawing(&self) -> watch::Receiver<bool> {
        self.surfaces.watch_drawing()
    }

    pub fn build(self) -> App {
        App::new(self)
    }
}
