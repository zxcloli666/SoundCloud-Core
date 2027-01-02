mod probe;
mod vpn;

pub use probe::check;
pub(crate) use probe::{app_probe, probed};

use std::time::Instant;

use futures_util::future::join_all;
use sc_net::Net;
use sc_net::attempt::millis;
use sc_net::dns::doh;
use sc_net::edge::{self, Edge};
use sc_net::fail::{Fail, FailKind};

use crate::model::{DohProbe, TargetCheck, TargetId, Trigger};

const HEALTH_PATH: &str = "/health";
const ROOT_PATH: &str = "/";
const RELAY_TARGETS: usize = 4;
const PRO_TARGETS: usize = 2;
const CALL_TARGETS: usize = 3;
const SOUNDCLOUD_HOST: &str = "api-v2.soundcloud.com";

pub struct Target {
    pub id: TargetId,
    pub node: Option<String>,
    pub host: String,
}

impl Target {
    pub fn pending(&self) -> TargetCheck {
        TargetCheck::pending(self.id, self.node.clone(), self.host.clone())
    }

    pub fn ours(&self) -> bool {
        !matches!(self.id, TargetId::SoundCloud | TargetId::Vpn)
    }

    pub(super) fn path(&self) -> &'static str {
        if self.id == TargetId::SoundCloud {
            ROOT_PATH
        } else {
            HEALTH_PATH
        }
    }
}

pub fn targets(edge: &Edge, call: bool) -> Vec<Target> {
    let calls = if call { edge.call_pool() } else { Vec::new() };
    listed(edge.relay_pool(), edge.pro_hosts(), calls)
}

pub fn targets_for(net: &Net, call: bool) -> Vec<Target> {
    let mut list = targets(net.edge(), call);
    if net.vpn_active() {
        let host = net
            .edge()
            .relay_pool()
            .into_iter()
            .next()
            .map(|node| format!("{node}.{}", edge::relay_zone()))
            .unwrap_or_else(|| net.edge().primary_relay_host("health"));
        let node = net.vpn_server_meta().map(|meta| meta.server_name);
        list.push(Target {
            id: TargetId::Vpn,
            node,
            host,
        });
    }
    list
}

fn listed(relays: Vec<String>, pros: Vec<String>, calls: Vec<(String, f64)>) -> Vec<Target> {
    let relays = relays.into_iter().take(RELAY_TARGETS).map(|node| Target {
        id: TargetId::Relay,
        host: format!("{node}.{}", edge::relay_zone()),
        node: Some(node),
    });
    let pros = pros.into_iter().take(PRO_TARGETS).map(|host| Target {
        id: TargetId::Pro,
        node: host.split('.').next().map(str::to_string),
        host,
    });
    let images = Target {
        id: TargetId::Images,
        node: None,
        host: edge::plain_host(edge::IMAGES),
    };
    let calls = calls
        .into_iter()
        .filter(|(_, weight)| *weight > 0.0)
        .take(CALL_TARGETS)
        .map(|(node, _)| Target {
            id: TargetId::Call,
            host: edge::call_host(&node),
            node: Some(node),
        });
    let soundcloud = Target {
        id: TargetId::SoundCloud,
        node: None,
        host: SOUNDCLOUD_HOST.to_string(),
    };
    relays
        .chain(pros)
        .chain([images])
        .chain(calls)
        .chain([soundcloud])
        .collect()
}

fn doh_sample_host(edge: &Edge) -> String {
    let node = edge.relay_pool().into_iter().next().unwrap_or_default();
    format!("{node}.{}", edge::relay_zone())
}

pub fn direct_allowed(net: &Net, trigger: Trigger) -> bool {
    trigger == Trigger::Manual
        || !net.is_proxied(&format!("https://{}/", doh_sample_host(net.edge())))
}

pub async fn doh_providers(net: &Net) -> Vec<DohProbe> {
    let sample = &doh_sample_host(net.edge());
    let doh = net.doh();
    join_all(doh::PROVIDERS.iter().map(|provider| async move {
        let started = Instant::now();
        let result = doh.query_with(provider, sample).await;
        let ms = Some(millis(started.elapsed()));
        let fail = match result {
            Ok(answer) if !answer.addrs.is_empty() => None,
            Ok(_) => Some(Fail {
                detail: Some("no address".to_string()),
                ..Fail::of(FailKind::Dns)
            }),
            Err(fail) => Some(fail),
        };
        DohProbe {
            provider: provider.id.to_string(),
            ok: fail.is_none(),
            ms,
            fail,
        }
    }))
    .await
}

pub fn internet_seen(targets: &[TargetCheck], doh: &[DohProbe]) -> bool {
    let answered = targets.iter().any(|target| {
        target.ok
            || target
                .doh
                .as_ref()
                .is_some_and(|answer| !answer.addrs.is_empty())
    });
    answered || doh.iter().any(|probe| probe.ok)
}

#[cfg(test)]
mod tests;
