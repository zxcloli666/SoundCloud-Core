mod judge;
mod resolve;

use std::collections::HashMap;
use std::error::Error;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures_util::future::{BoxFuture, FutureExt, Shared};
use tokio::runtime::Handle;
use tokio::time::Instant;
use wreq::dns::{Addrs, Name, Resolve, Resolving};

use self::judge::{Judgement, dns_error, millis};
pub(super) use self::judge::{capped, listed, usable};
use super::cache::Cache;
use super::{Config, DnsError, Scope, normalize, scope};
use crate::fail::{Fail, FailKind, Phase};

const TRUSTED_FRESH: Duration = Duration::from_secs(30);
pub(super) const SEEN_CAPACITY: usize = 64;

pub(super) type Found = Result<Vec<IpAddr>, Fail>;
type Search = BoxFuture<'static, Result<Vec<IpAddr>, DnsError>>;
type Flight = Shared<Search>;
pub(super) type Check = Shared<BoxFuture<'static, bool>>;

#[derive(Default)]
pub(super) struct Memory {
    pub(super) cache: Cache,
    pub(super) seen: HashMap<String, (Vec<IpAddr>, Instant)>,
    trusted: HashMap<String, (Vec<IpAddr>, Instant)>,
    pub(super) suspected: HashMap<String, Instant>,
    pub(super) distrusted_until: Option<Instant>,
    pub(super) warmed_at: Option<Instant>,
    pub(super) checks: HashMap<String, Check>,
    pub(super) epoch: u64,
    flights: HashMap<String, Flight>,
}

pub(super) struct Inner {
    pub(super) config: Config,
    runtime: Option<Handle>,
    memory: Mutex<Memory>,
}

#[derive(Clone)]
pub struct Fallback(pub(super) Arc<Inner>);

impl Fallback {
    pub fn new(config: Config) -> Self {
        Self::with_runtime(config, Handle::try_current().ok())
    }

    pub fn with_runtime(config: Config, runtime: Option<Handle>) -> Self {
        Self(Arc::new(Inner {
            config,
            runtime,
            memory: Mutex::new(Memory::default()),
        }))
    }

    pub(super) fn runtime(&self) -> Option<Handle> {
        Handle::try_current()
            .ok()
            .or_else(|| self.0.runtime.clone())
    }

    pub(super) fn spawn(&self, task: impl Future<Output = ()> + Send + 'static) {
        if let Some(handle) = self.runtime() {
            handle.spawn(task);
        }
    }

    pub(super) fn memory(&self) -> MutexGuard<'_, Memory> {
        self.0
            .memory
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    pub(super) fn known(&self, host: &str) -> bool {
        scope(host) == Scope::Ours && (self.0.config.known)(host)
    }

    pub async fn lookup(&self, host: &str) -> Result<Vec<IpAddr>, DnsError> {
        let host = normalize(host);
        if scope(&host) == Scope::Local {
            return (self.0.config.system)(host.clone())
                .await
                .map_err(|fail| dns_error(&host, FailKind::Dns, fail.to_string()));
        }
        if let Some(hit) = self.memory().cache.fresh(&host, Instant::now()) {
            return Ok(hit);
        }
        if let Some(hit) = self.trusted_answer(&host) {
            return Ok(hit);
        }
        self.flight(host).await
    }

    pub fn trusts(&self, host: &str) -> bool {
        let host = normalize(host);
        !self.distrusted(Instant::now()) && self.memory().trusted.contains_key(&host)
    }

    fn trusted_answer(&self, host: &str) -> Option<Vec<IpAddr>> {
        let now = Instant::now();
        if self.distrusted(now) {
            return None;
        }
        self.memory()
            .trusted
            .get(host)
            .filter(|(_, at)| now.duration_since(*at) < TRUSTED_FRESH)
            .map(|(addrs, _)| addrs.clone())
    }

    fn judged(&self, host: &str, scope: Scope, judgement: &Judgement) {
        if scope != Scope::Ours {
            return;
        }
        let mut memory = self.memory();
        match judgement {
            Judgement::Sane(addrs) => {
                if !memory.trusted.contains_key(host) && memory.trusted.len() >= SEEN_CAPACITY {
                    let oldest = memory
                        .trusted
                        .iter()
                        .min_by_key(|(_, (_, at))| *at)
                        .map(|(host, _)| host.clone());
                    if let Some(oldest) = oldest {
                        memory.trusted.remove(&oldest);
                    }
                }
                memory
                    .trusted
                    .insert(host.to_string(), (addrs.clone(), Instant::now()));
            }
            Judgement::Garbage { definitive: true } | Judgement::Truth => {
                memory.trusted.remove(host);
            }
            Judgement::Garbage { definitive: false } => {}
        }
    }

    pub async fn ready(&self, host: &str, budget: Duration) -> Result<(), Fail> {
        match tokio::time::timeout(budget, self.lookup(host)).await {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(error)) => Err(Fail {
                detail: Some(error.reason),
                ..Fail::of(error.kind)
            }),
            Err(_) => Err(Fail {
                phase: Some(Phase::Dns),
                ..Fail::timeout_after(millis(budget))
            }),
        }
    }

    fn flight(&self, host: String) -> Flight {
        let mut memory = self.memory();
        if let Some(flight) = memory.flights.get(&host) {
            return flight.clone();
        }
        let this = self.clone();
        let key = host.clone();
        let search = async move {
            let found = this.find(&key).await;
            this.memory().flights.remove(&key);
            found
        }
        .boxed();
        let flight = self.detached(&host, search).shared();
        memory.flights.insert(host, flight.clone());
        flight
    }

    fn detached(&self, host: &str, search: Search) -> Search {
        let Some(runtime) = self.runtime() else {
            return search;
        };
        let task = runtime.spawn(search);
        let this = self.clone();
        let host = host.to_string();
        async move {
            task.await.unwrap_or_else(|error| {
                this.memory().flights.remove(&host);
                Err(dns_error(&host, FailKind::Dns, error.to_string()))
            })
        }
        .boxed()
    }
}

impl Resolve for Fallback {
    fn resolve(&self, name: Name) -> Resolving {
        let this = self.clone();
        let host = name.as_str().to_string();
        Box::pin(async move {
            let found = this
                .lookup(&host)
                .await
                .map_err(|error| -> Box<dyn Error + Send + Sync> { Box::new(error) })?;
            let addrs: Addrs = Box::new(found.into_iter().map(|ip| SocketAddr::new(ip, 0)));
            Ok(addrs)
        })
    }
}
