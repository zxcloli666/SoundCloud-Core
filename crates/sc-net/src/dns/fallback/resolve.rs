use std::net::IpAddr;
use std::time::Duration;

use futures_util::future::BoxFuture;
use tokio::time::Instant;

use super::judge::{Judgement, capped, described, dns_error, judge, listed, millis, usable};
use super::{Fallback, Found, SEEN_CAPACITY};
use crate::dns::{DnsError, Scope, scope, wire};
use crate::fail::{Fail, FailKind};

const GARBAGE_DISTRUST: Duration = Duration::from_secs(600);
const SYSTEM_PATIENCE: Duration = Duration::from_secs(8);

impl Fallback {
    pub(super) async fn find(&self, host: &str) -> Result<Vec<IpAddr>, DnsError> {
        let scope = scope(host);
        let known = self.known(host);
        if known && !self.tunnels(host) && self.distrusted(Instant::now()) {
            return self.doh_first(host, scope).await;
        }
        let mut lookup = (self.0.config.system)(host.to_string());
        let system = if scope == Scope::Ours {
            let budget = self.0.config.system_budget;
            match tokio::time::timeout(budget, &mut lookup).await {
                Ok(found) => found,
                Err(_) => return self.outwait(host, scope, known, lookup).await,
            }
        } else {
            lookup.await
        };
        self.remember(host, &system);
        let judgement = judge(scope, known, &system);
        self.judged(host, scope, &judgement);
        match judgement {
            Judgement::Sane(addrs) => Ok(addrs),
            Judgement::Truth => Err(dns_error(host, FailKind::Dns, described(&system))),
            Judgement::Garbage { definitive } => match self.ask_doh(host).await {
                Ok(addrs) => {
                    if known && definitive {
                        self.distrust_garbage(host, &system);
                    }
                    Ok(addrs)
                }
                Err(doh) => self.rescue(host, &system, doh),
            },
        }
    }

    async fn doh_first(&self, host: &str, scope: Scope) -> Result<Vec<IpAddr>, DnsError> {
        let doh = match self.ask_doh(host).await {
            Ok(addrs) => return Ok(addrs),
            Err(fail) => fail,
        };
        let lookup = (self.0.config.system)(host.to_string());
        let system = self.patient(host, scope, lookup, Duration::ZERO).await;
        self.settle(host, scope, false, &system, doh)
    }

    async fn outwait(
        &self,
        host: &str,
        scope: Scope,
        known: bool,
        lookup: BoxFuture<'static, Found>,
    ) -> Result<Vec<IpAddr>, DnsError> {
        let budget = self.0.config.system_budget;
        self.remember(host, &Err(Fail::timeout_after(millis(budget))));
        let late = self.patient(host, scope, lookup, budget);
        let doh = self.ask_doh(host);
        tokio::pin!(late, doh);
        tokio::select! {
            answer = &mut doh => match answer {
                Ok(addrs) => Ok(addrs),
                Err(fail) => self.settle(host, scope, known, &late.await, fail),
            },
            system = &mut late => {
                let judgement = judge(scope, known, &system);
                self.judged(host, scope, &judgement);
                match judgement {
                    Judgement::Sane(addrs) => Ok(addrs),
                    Judgement::Garbage { .. } | Judgement::Truth => match doh.await {
                        Ok(addrs) => Ok(addrs),
                        Err(fail) => self.rescue(host, &system, fail),
                    },
                }
            }
        }
    }

    async fn patient(
        &self,
        host: &str,
        scope: Scope,
        lookup: BoxFuture<'static, Found>,
        waited: Duration,
    ) -> Found {
        let found = if scope == Scope::Ours {
            tokio::time::timeout(SYSTEM_PATIENCE.saturating_sub(waited), lookup)
                .await
                .unwrap_or_else(|_| Err(Fail::timeout_after(millis(SYSTEM_PATIENCE))))
        } else {
            lookup.await
        };
        self.remember(host, &found);
        found
    }

    fn settle(
        &self,
        host: &str,
        scope: Scope,
        known: bool,
        system: &Found,
        doh: Fail,
    ) -> Result<Vec<IpAddr>, DnsError> {
        match judge(scope, known, system) {
            Judgement::Sane(addrs) => Ok(addrs),
            Judgement::Garbage { .. } | Judgement::Truth => self.rescue(host, system, doh),
        }
    }

    pub(in crate::dns) fn tunnels(&self, host: &str) -> bool {
        self.memory()
            .seen
            .get(host)
            .is_some_and(|(addrs, _)| addrs.iter().any(|ip| wire::tunnelled(*ip)))
    }

    fn distrust_garbage(&self, host: &str, system: &Found) {
        if self.distrust(GARBAGE_DISTRUST) {
            tracing::warn!(
                "[DNS] {host}: system answer {} is unusable, using DoH for 10 min",
                described(system)
            );
        }
        self.warm();
    }

    fn remember(&self, host: &str, found: &Found) {
        let now = Instant::now();
        let addrs = found.as_ref().cloned().unwrap_or_default();
        let mut memory = self.memory();
        if !memory.seen.contains_key(host) && memory.seen.len() >= SEEN_CAPACITY {
            let oldest = memory
                .seen
                .iter()
                .min_by_key(|(_, (_, at))| *at)
                .map(|(host, _)| host.clone());
            if let Some(oldest) = oldest {
                memory.seen.remove(&oldest);
            }
        }
        memory.seen.insert(host.to_string(), (addrs, now));
    }

    pub(in crate::dns) async fn ask_doh(&self, host: &str) -> Found {
        if self.memory().cache.failed_recently(host, Instant::now()) {
            return Err(Fail {
                detail: Some("doh failed moments ago".to_string()),
                ..Fail::of(FailKind::Dns)
            });
        }
        let answer = (self.0.config.doh)(host.to_string()).await;
        let now = Instant::now();
        let mut memory = self.memory();
        match answer {
            Ok(answer) => {
                let addrs = capped(usable(scope(host), &answer.addrs));
                if addrs.is_empty() {
                    memory.cache.fail(host, now);
                    let (kind, detail) = if answer.addrs.is_empty() {
                        (
                            FailKind::Dns,
                            format!("no such name at {}", answer.provider),
                        )
                    } else {
                        let garbage = listed(&answer.addrs);
                        (
                            FailKind::DnsBogus,
                            format!("{} answered {garbage}", answer.provider),
                        )
                    };
                    return Err(Fail {
                        detail: Some(detail),
                        ..Fail::of(kind)
                    });
                }
                memory.cache.put(host, addrs.clone(), answer.ttl, now);
                Ok(addrs)
            }
            Err(fail) => {
                memory.cache.fail(host, now);
                Err(fail)
            }
        }
    }

    fn rescue(&self, host: &str, system: &Found, doh: Fail) -> Result<Vec<IpAddr>, DnsError> {
        if let Some(stale) = self.memory().cache.stale(host, Instant::now()) {
            return Ok(stale);
        }
        let kind = match system {
            Ok(addrs) if !addrs.is_empty() => FailKind::DnsBogus,
            _ => FailKind::Dns,
        };
        let reason = format!("system {}; doh {doh}", described(system));
        Err(dns_error(host, kind, reason))
    }
}
