use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use ts_rs::TS;

use crate::bytes::BytesMethod;
use crate::error::RpcError;
use crate::names::{is_family, is_name};
use crate::types::Types;
use crate::wire::{ClientMsg, ServerMsg};

pub(crate) type Reply = Pin<Box<dyn Future<Output = Result<Value, RpcError>> + Send>>;
type Handler<S> = Box<dyn Fn(S, Value) -> Reply + Send + Sync>;

pub struct Router<S> {
    pub(crate) methods: BTreeMap<String, Method<S>>,
    pub(crate) bytes: BTreeMap<String, BytesMethod<S>>,
    pub(crate) slices: BTreeMap<String, String>,
    pub(crate) families: BTreeMap<String, String>,
    pub(crate) events: BTreeMap<String, String>,
    pub(crate) types: Types,
}

pub(crate) struct Method<S> {
    handler: Handler<S>,
    pub(crate) args: String,
    pub(crate) out: String,
}

impl<S: Send + 'static> Router<S> {
    pub fn new() -> Self {
        let mut types = Types::default();
        types.add::<ServerMsg>();
        types.add::<ClientMsg>();
        types.add::<RpcError>();
        Self {
            methods: BTreeMap::new(),
            bytes: BTreeMap::new(),
            slices: BTreeMap::new(),
            families: BTreeMap::new(),
            events: BTreeMap::new(),
            types,
        }
    }

    pub fn method<A, O, F, Fut>(&mut self, name: &str, handler: F) -> &mut Self
    where
        A: DeserializeOwned + TS + 'static,
        O: Serialize + TS + 'static,
        F: Fn(S, A) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<O, RpcError>> + Send + 'static,
    {
        self.claim_method(name);
        let handler: Handler<S> = Box::new(move |state, args| match serde_json::from_value(args) {
            Ok(args) => {
                let reply = handler(state, args);
                Box::pin(async move { to_json(reply.await?) })
            }
            Err(error) => Box::pin(async move { Err(RpcError::bad_args(error)) }),
        });
        let method = Method {
            handler,
            args: self.types.add::<A>(),
            out: self.types.add::<O>(),
        };
        self.methods.insert(name.to_owned(), method);
        self
    }

    pub fn slice<T: TS + 'static>(&mut self, key: &str) -> &mut Self {
        assert!(is_name(key), "bad slice key {key}");
        self.claim_push_key(key);
        let ty = self.types.add::<T>();
        self.slices.insert(key.to_owned(), ty);
        self
    }

    pub fn family<T: TS + 'static>(&mut self, prefix: &str) -> &mut Self {
        assert!(is_family(prefix), "bad family prefix {prefix}");
        self.claim_push_key(prefix);
        let ty = self.types.add::<T>();
        self.families.insert(prefix.to_owned(), ty);
        self
    }

    pub fn event<T: TS + 'static>(&mut self, name: &str) -> &mut Self {
        assert!(is_name(name), "bad event name {name}");
        self.claim_push_key(name);
        let ty = self.types.add::<T>();
        self.events.insert(name.to_owned(), ty);
        self
    }

    pub async fn dispatch(&self, state: S, name: &str, args: Value) -> Result<Value, RpcError> {
        let Some(method) = self.methods.get(name) else {
            return Err(RpcError::unknown_method(name));
        };
        (method.handler)(state, args).await
    }

    pub fn has_method(&self, name: &str) -> bool {
        self.methods.contains_key(name)
    }

    pub fn knows(&self, name: &str) -> bool {
        self.methods.contains_key(name)
            || self.bytes.contains_key(name)
            || self.slices.contains_key(name)
            || self.families.contains_key(name)
            || self.events.contains_key(name)
    }

    pub(crate) fn claim_method(&self, name: &str) {
        assert!(is_name(name), "bad method name {name}");
        let taken = self.methods.contains_key(name) || self.bytes.contains_key(name);
        assert!(!taken, "method {name} registered twice");
    }

    fn claim_push_key(&self, key: &str) {
        let taken = self.slices.contains_key(key)
            || self.families.contains_key(key)
            || self.events.contains_key(key);
        assert!(!taken, "push key {key} registered twice");
    }
}

pub(crate) fn to_json<O: Serialize>(out: O) -> Result<Value, RpcError> {
    serde_json::to_value(out).map_err(|e| RpcError::internal(e.to_string()))
}

impl<S: Send + 'static> Default for Router<S> {
    fn default() -> Self {
        Self::new()
    }
}
