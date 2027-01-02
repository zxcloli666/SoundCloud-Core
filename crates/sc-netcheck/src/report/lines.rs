use std::net::IpAddr;

use chrono::{Local, TimeZone};
use sc_i18n::{Lang, text as i18n_text, text_with};
use sc_net::PathEvent;
use sc_net::edge::Tier;

use super::DOT;
use crate::model::{DohProbe, EdgeSnapshot, EnvInfo, NetReport, VolumeProbe};
use crate::summary;

const MAX_ARGS: usize = 160;

pub(super) fn volume_line(volume: &VolumeProbe, lang: Lang) -> String {
    let state = if volume.cut { "cut" } else { "ok" };
    let host = if volume.host.is_empty() {
        String::new()
    } else {
        format!(" at {}", volume.host)
    };
    let head = text_with(
        lang,
        "netcheck.report_first_relay_download",
        &[("state", state), ("host", &host)],
    );
    let kb = (volume.bytes / 1024).to_string();
    let after = text_with(
        lang,
        "netcheck.report_after_kb",
        &[("shape", &volume.shape), ("kb", &kb)],
    );
    format!(
        "{head}{DOT}{after}{DOT}{} ms{DOT}{}",
        volume.ms,
        summary::speed_in(volume.speed, lang)
    )
}

fn short(text: &str) -> String {
    if text.chars().count() <= MAX_ARGS {
        return text.to_string();
    }
    let head: String = text.chars().take(MAX_ARGS).collect();
    format!("{head} ...")
}

pub(super) fn listed(items: Vec<String>) -> String {
    joined(items, ",")
}

fn joined(items: Vec<String>, sep: &str) -> String {
    if items.is_empty() {
        "-".to_string()
    } else {
        items.join(sep)
    }
}

pub(super) fn yes_no(flag: bool, lang: Lang) -> String {
    if flag {
        i18n_text(lang, "netcheck.report_yes")
    } else {
        i18n_text(lang, "netcheck.report_no")
    }
}

fn time(at_ms: u64, format: &str) -> String {
    Local
        .timestamp_millis_opt(at_ms as i64)
        .single()
        .map(|at| at.format(format).to_string())
        .unwrap_or_else(|| "-".to_string())
}

pub(super) fn app_line(report: &NetReport) -> String {
    let trigger = match &report.reason {
        Some(reason) => format!("{} ({reason})", report.trigger.as_str()),
        None => report.trigger.as_str().to_string(),
    };
    format!(
        "app {}{DOT}{} {}{DOT}{}{DOT}{}{DOT}{trigger}{DOT}{:.1} s",
        report.app.version,
        report.app.os,
        report.app.arch,
        report.app.install,
        time(report.at_ms, "%Y-%m-%d %H:%M"),
        f64::from(report.duration_ms) / 1000.0
    )
}

pub(super) fn env_line(env: &EnvInfo, lang: Lang) -> String {
    let mut parts: Vec<String> = Vec::new();
    for tool in &env.dpi {
        match &tool.args {
            Some(args) => parts.push(format!("{}: \"{}\"", tool.name, short(args))),
            None => parts.push(tool.name.clone()),
        }
    }
    for service in &env.services {
        let mut part = format!("service {}", service.name);
        if let Some(image) = &service.image {
            part.push_str(&format!(": \"{}\"", short(image)));
        }
        if let Some(strategy) = &service.strategy {
            part.push_str(&format!(" ({})", short(strategy)));
        }
        if let Some(start) = service.start {
            part.push_str(&format!(" start={start}"));
        }
        if let Some(state) = service.state {
            part.push_str(&format!(" state={}", state.as_str()));
        }
        parts.push(part);
    }
    if let Some(config) = &env.zapret_config {
        let values: Vec<String> = config
            .values
            .iter()
            .map(|(key, value)| format!("{key}={}", short(value)))
            .collect();
        parts.push(format!("config {}: {}", config.path, values.join(" ")));
    }
    if !env.units.is_empty() {
        parts.push(format!("units {}", env.units.join(",")));
    }
    if parts.is_empty() {
        parts.push(i18n_text(lang, "netcheck.report_no_dpi_tools"));
    }
    parts.push(format!(
        "tcp timestamps: {}",
        env.tcp_timestamps.as_deref().unwrap_or("-")
    ));
    let env_proxy = if env.env_proxy.is_empty() {
        String::new()
    } else {
        format!(" (env {})", env.env_proxy.join(","))
    };
    parts.push(format!("proxy: {}{env_proxy}", yes_no(env.proxy, lang)));
    parts.push(format!("vpn: {}", listed(env.vpn.clone())));
    if let Some(sandbox) = &env.sandbox {
        parts.push(format!("sandbox: {sandbox}"));
    }
    if !env.notes.is_empty() {
        parts.push(format!("notes: {}", env.notes.join(",")));
    }
    format!("env: {}", parts.join(DOT))
}

pub(super) fn dns_line(servers: &[IpAddr], doh: &[DohProbe]) -> String {
    let servers = listed(servers.iter().map(IpAddr::to_string).collect());
    let doh = joined(
        doh.iter()
            .map(|probe| {
                let outcome = match (&probe.fail, probe.ms) {
                    (Some(fail), _) => format!("fail {}", fail.kind.as_str()),
                    (None, Some(ms)) => format!("ok {ms}ms"),
                    (None, None) => "ok".to_string(),
                };
                format!("{} {outcome}", probe.provider)
            })
            .collect(),
        ", ",
    );
    format!("dns servers: {servers}{DOT}doh: {doh}")
}

pub(super) fn edge_line(edge: &EdgeSnapshot) -> String {
    let pins = joined(
        edge.pins
            .iter()
            .map(|(origin, left_ms)| {
                let tier = if edge.vpn.contains(origin) {
                    "vpn"
                } else if edge.pro.contains(origin) {
                    "pro"
                } else {
                    "relay"
                };
                format!("{origin} {tier} {}m left", left_ms.div_ceil(60_000))
            })
            .collect(),
        ", ",
    );
    format!("edge: {pins}{DOT}pool {}", joined(edge.pool.clone(), " "))
}

pub(super) fn event_line(event: &PathEvent) -> String {
    let tier = match event.tier {
        Tier::Direct => "direct",
        Tier::Relay => "relay",
        Tier::Pro => "pro",
        Tier::Vpn => "vpn",
    };
    let result = match (event.ok, event.fail, event.status) {
        (true, _, Some(status)) => format!("ok {status}"),
        (true, _, None) => "ok".to_string(),
        (false, Some(kind), _) => format!("fail {}", kind.as_str()),
        (false, None, Some(status)) => format!("fail {status}"),
        (false, None, None) => "fail".to_string(),
    };
    let ms = event.ms.map_or_else(String::new, |ms| format!(" {ms}ms"));
    format!(
        "{} {} {tier} {} {result}{ms} ({})",
        time(event.at_ms, "%H:%M:%S"),
        event.origin,
        event.role.as_str(),
        event.source
    )
}
