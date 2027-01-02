use std::time::Instant;

use super::name::{self, Key};
use super::state::Inner;
use super::{Hop, Tier, through_pro};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pro {
    Never,
    WhenPinned,
    Last,
}

pub fn media_plan_in(inner: &Inner, url: &str, now: Instant) -> Vec<Hop> {
    let Key::Service(label) = name::key_of(url) else {
        return Vec::new();
    };
    let level = inner.level(label, now);
    let relays = relay_hops(inner, url, label, now);
    let pros = staged_hops(inner, label);
    let vpn = vpn_hop(inner, url, label, now);
    if level == Tier::Vpn && !vpn.is_empty() {
        return [vpn, relays].concat();
    }
    if level == Tier::Pro {
        [pros, relays, vpn].concat()
    } else {
        [relays, pros, vpn].concat()
    }
}

pub fn plan_in(inner: &Inner, url: &str, pro: Pro, now: Instant) -> Vec<Hop> {
    match name::key_of(url) {
        Key::Service(label) => hops_in(inner, url, label, pro, now),
        Key::Unknown(host) => {
            tracing::error!("[Edge] {host}: unknown service, no route");
            Vec::new()
        }
        Key::Foreign => vec![Hop::unplanned(url)],
    }
}

fn hops_in(inner: &Inner, url: &str, label: &'static str, pro: Pro, now: Instant) -> Vec<Hop> {
    let mut level = inner.level(label, now);
    if pro == Pro::Never && level == Tier::Pro {
        level = Tier::Relay;
    }
    let relays = relay_hops(inner, url, label, now);
    let vpn = vpn_hop(inner, url, label, now);

    if level == Tier::Vpn && !vpn.is_empty() {
        return [vpn, relays].concat();
    }

    let pros = match pro {
        Pro::Never => Vec::new(),
        Pro::WhenPinned if level != Tier::Pro => Vec::new(),
        Pro::WhenPinned | Pro::Last => pro_hops(inner, url, label),
    };

    if !name::has_direct(label) {
        return if level == Tier::Pro {
            [pros, relays, vpn].concat()
        } else {
            [relays, pros, vpn].concat()
        };
    }
    if level == Tier::Pro && !pros.is_empty() {
        return [pros, vpn].concat();
    }
    let direct = direct_hop(url, label);
    if level == Tier::Direct {
        [direct, relays, vpn].concat()
    } else {
        [relays, direct, vpn].concat()
    }
}

fn relay_hops(inner: &Inner, url: &str, label: &str, now: Instant) -> Vec<Hop> {
    inner
        .relay_nodes(now)
        .iter()
        .filter_map(|node| name::on_host(url, &name::relay_host(label, node)))
        .map(|url| Hop {
            url,
            tier: Tier::Relay,
            origin: label.to_string(),
        })
        .collect()
}

fn pro_hops(inner: &Inner, url: &str, label: &str) -> Vec<Hop> {
    let Some(carried) = name::on_host(url, &name::plain_host(label)) else {
        return Vec::new();
    };
    inner
        .pro_routes()
        .iter()
        .map(|route| Hop {
            url: through_pro(route, &carried),
            tier: Tier::Pro,
            origin: label.to_string(),
        })
        .collect()
}

fn staged_hops(inner: &Inner, label: &str) -> Vec<Hop> {
    inner
        .pro_hosts()
        .into_iter()
        .map(|host| Hop {
            url: format!("https://{host}"),
            tier: Tier::Pro,
            origin: label.to_string(),
        })
        .collect()
}

fn direct_hop(url: &str, label: &str) -> Vec<Hop> {
    name::on_host(url, &name::plain_host(label))
        .map(|url| Hop {
            url,
            tier: Tier::Direct,
            origin: label.to_string(),
        })
        .into_iter()
        .collect()
}

fn vpn_hop(inner: &Inner, url: &str, label: &str, now: Instant) -> Vec<Hop> {
    if !inner.vpn_available() {
        return Vec::new();
    }
    let host = if name::has_direct(label) {
        name::plain_host(label)
    } else {
        let nodes = inner.relay_nodes(now);
        let first = nodes.first().map_or("r1", String::as_str);
        name::relay_host(label, first)
    };
    name::on_host(url, &host)
        .map(|url| Hop {
            url,
            tier: Tier::Vpn,
            origin: label.to_string(),
        })
        .into_iter()
        .collect()
}
