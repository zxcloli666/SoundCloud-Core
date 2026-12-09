use std::any::{Any, TypeId};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sc_rpc::{Raw, Router, RpcError};
use serde::Serialize;
use serde_json::Value;
use tokio::runtime::Handle;
use tokio::sync::watch;

use crate::builder::{Builder, Config};
use crate::builtin::WindowState;
use crate::feed::Feed;
use crate::ports::Ports;
use crate::route::{Handler, Request, Response};
use crate::scope::{self, Scope};
use crate::slice::Slice;
use crate::store::{Snapshot, Store};
use crate::stream::{Listener, Stream};
use crate::surfaces::Surfaces;

#[derive(Clone)]
pub struct App {
    inner: Arc<Inner>,
}

struct Inner {
    config: Config,
    runtime: Handle,
    ports: Ports,
    store: Store,
    router: Router<App>,
    routes: HashMap<String, Handler>,
    states: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
    window: Slice<WindowState>,
    surfaces: Surfaces,
    shares: Arc<HashSet<String>>,
    streams: HashMap<String, Stream>,
}

impl App {
    pub fn builder(config: Config, runtime: Handle, ports: Ports) -> Builder {
        Builder::new(config, runtime, ports)
    }

    pub(crate) fn new(builder: Builder) -> Self {
        let inner = Inner {
            config: builder.config,
            runtime: builder.runtime,
            ports: builder.ports,
            store: builder.store,
            router: builder.router,
            routes: builder.routes,
            states: builder.states,
            window: builder.window,
            surfaces: builder.surfaces,
            shares: Arc::new(builder.shares),
            streams: builder.streams,
        };
        Self {
            inner: Arc::new(inner),
        }
    }

    pub async fn dispatch(&self, method: &str, args: Value) -> Result<Value, RpcError> {
        self.inner.router.dispatch(self.clone(), method, args).await
    }

    pub async fn dispatch_args<A: Serialize>(
        &self,
        method: &str,
        args: A,
    ) -> Result<Value, RpcError> {
        let body = serde_json::to_value(args)
            .map_err(|err| RpcError::new(RpcError::INTERNAL, err.to_string()))?;
        self.dispatch(method, body).await
    }

    pub fn has_method(&self, method: &str) -> bool {
        self.inner.router.has_method(method)
    }

    pub async fn dispatch_bytes(&self, method: &str, raw: Raw) -> Result<Value, RpcError> {
        self.inner
            .router
            .dispatch_bytes(self.clone(), method, raw)
            .await
    }

    pub fn bytes_limit(&self, method: &str) -> Option<usize> {
        self.inner.router.bytes_limit(method)
    }

    pub fn allows(&self, scope: Scope, name: &str) -> bool {
        scope::allows(&self.inner.shares, scope, name)
    }

    pub async fn serve(&self, route: &str, request: Request) -> Response {
        if request
            .path
            .split(['/', '\\'])
            .any(|segment| segment == "..")
        {
            return Response::new(400);
        }
        match self.inner.routes.get(route) {
            Some(handler) => handler(self.clone(), request).await,
            None => Response::new(404),
        }
    }

    pub fn feed(&self, scope: Scope) -> Feed {
        Feed::new(self.inner.store.clone(), scope, self.inner.shares.clone())
    }

    pub fn listen(&self, scope: Scope, name: &str) -> Option<Listener> {
        if !scope::allows(&self.inner.shares, scope, name) {
            return None;
        }
        self.inner.streams.get(name).map(Stream::listen)
    }

    pub fn has_stream(&self, scope: Scope, name: &str) -> bool {
        scope::allows(&self.inner.shares, scope, name) && self.inner.streams.contains_key(name)
    }

    pub fn snapshot(&self, keys: &[String]) -> Snapshot {
        self.inner.store.snapshot(keys)
    }

    pub fn typescript(&self) -> String {
        self.inner.router.typescript()
    }

    pub fn write_typescript(&self, dir: &Path) -> io::Result<PathBuf> {
        self.inner.router.write_typescript(dir)
    }

    pub fn state<T: Send + Sync + 'static>(&self) -> &T {
        self.inner
            .states
            .get(&TypeId::of::<T>())
            .and_then(|state| state.downcast_ref())
            .unwrap_or_else(|| panic!("{} is not provided", std::any::type_name::<T>()))
    }

    pub fn config(&self) -> &Config {
        &self.inner.config
    }

    pub fn runtime(&self) -> &Handle {
        &self.inner.runtime
    }

    pub fn ports(&self) -> &Ports {
        &self.inner.ports
    }

    pub fn store(&self) -> &Store {
        &self.inner.store
    }

    pub fn window(&self) -> &Slice<WindowState> {
        &self.inner.window
    }

    pub fn set_surface(&self, id: &str, visible: bool) {
        self.inner.surfaces.set_native(id, visible);
    }

    pub fn drop_surface(&self, id: &str) {
        self.inner.surfaces.drop_surface(id);
    }

    pub fn set_page_surface(&self, id: &str, conn: u64, visible: bool) {
        self.inner.surfaces.set_page(id, conn, visible);
    }

    pub fn drop_page_surface(&self, id: &str, conn: u64) {
        self.inner.surfaces.drop_page(id, conn);
    }

    pub fn native_surface(&self, id: &str) -> Option<bool> {
        self.inner.surfaces.native(id)
    }

    pub fn drawing(&self) -> bool {
        self.inner.surfaces.drawing()
    }

    pub fn watch_drawing(&self) -> watch::Receiver<bool> {
        self.inner.surfaces.watch_drawing()
    }

    pub fn watch_surfaces(&self) -> watch::Receiver<u64> {
        self.inner.surfaces.watch_rev()
    }
}
