use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sc_rpc::{Router, RpcError};
use serde_json::Value;
use tokio::runtime::Handle;

use crate::builder::{Builder, Config};
use crate::feed::Feed;
use crate::ports::Ports;
use crate::route::{Handler, Request, Response};
use crate::store::{Snapshot, Store};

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
        };
        Self {
            inner: Arc::new(inner),
        }
    }

    pub async fn dispatch(&self, method: &str, args: Value) -> Result<Value, RpcError> {
        self.inner.router.dispatch(self.clone(), method, args).await
    }

    pub fn has_method(&self, method: &str) -> bool {
        self.inner.router.has_method(method)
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

    pub fn feed(&self) -> Feed {
        Feed::new(self.inner.store.clone())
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
}
