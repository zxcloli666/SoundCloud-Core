use std::future::Future;

use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;

use crate::error::RpcError;
use crate::names::is_header;
use crate::raw::Raw;
use crate::router::{Reply, Router, to_json};

type Handler<S> = Box<dyn Fn(S, Raw) -> Reply + Send + Sync>;

pub(crate) struct BytesMethod<S> {
    handler: Handler<S>,
    pub(crate) limit: usize,
    pub(crate) headers: Vec<String>,
    pub(crate) out: String,
}

impl<S: Send + 'static> Router<S> {
    pub fn method_bytes<O, F, Fut>(
        &mut self,
        name: &str,
        limit: usize,
        headers: &[&str],
        handler: F,
    ) -> &mut Self
    where
        O: Serialize + TS + 'static,
        F: Fn(S, Raw) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<O, RpcError>> + Send + 'static,
    {
        self.claim_method(name);
        assert!(
            headers.iter().all(|header| is_header(header)),
            "bad header name in {name}"
        );
        let handler: Handler<S> = Box::new(move |state, raw| {
            let reply = handler(state, raw);
            Box::pin(async move { to_json(reply.await?) })
        });
        let method = BytesMethod {
            handler,
            limit,
            headers: headers.iter().map(|header| header.to_string()).collect(),
            out: self.types.add::<O>(),
        };
        self.bytes.insert(name.to_owned(), method);
        self
    }

    pub fn bytes_limit(&self, name: &str) -> Option<usize> {
        self.bytes.get(name).map(|method| method.limit)
    }

    pub async fn dispatch_bytes(&self, state: S, name: &str, raw: Raw) -> Result<Value, RpcError> {
        let Some(method) = self.bytes.get(name) else {
            return Err(RpcError::unknown_method(name));
        };
        if raw.body.len() > method.limit {
            return Err(RpcError::too_large(method.limit));
        }
        let headers = raw
            .headers
            .into_iter()
            .filter(|(key, _)| {
                method
                    .headers
                    .iter()
                    .any(|known| key.eq_ignore_ascii_case(known))
            })
            .collect();
        let raw = Raw {
            body: raw.body,
            headers,
        };
        (method.handler)(state, raw).await
    }
}
