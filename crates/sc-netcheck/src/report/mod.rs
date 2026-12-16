mod lines;
mod target;

use sc_i18n::{Lang, text as i18n_text};

use self::lines::{
    app_line, dns_line, edge_line, env_line, event_line, listed, volume_line, yes_no,
};
use self::target::{target_line, target_parts};
use crate::model::NetReport;
use crate::summary;

const MAX_TEXT: usize = 8 * 1024;
pub(super) const DOT: &str = " · ";

pub fn text(report: &NetReport) -> String {
    text_in(report, Lang::En)
}

pub fn text_in(report: &NetReport, lang: Lang) -> String {
    let mut head = vec![
        i18n_text(lang, "netcheck.report_title"),
        app_line(report),
        format!(
            "verdict: {}{DOT}hint: {}{DOT}remote: {}{DOT}internet: {}",
            report.verdict.as_str(),
            report.hint.as_str(),
            report.remote.as_str(),
            report.internet.as_str()
        ),
    ];
    head.extend(summary::lines_in(report, lang));
    match &report.env {
        Some(env) => {
            head.push(env_line(env, lang));
            head.push(dns_line(&env.dns_servers, &report.doh));
        }
        None => {
            let reason = if report.probe_missing {
                i18n_text(lang, "netcheck.report_probe_missing")
            } else {
                i18n_text(lang, "netcheck.report_probe_unavailable")
            };
            head.push(format!("env: {reason}"));
            if !report.doh.is_empty() {
                head.push(dns_line(&[], &report.doh));
            }
        }
    }
    head.extend(
        report
            .targets
            .iter()
            .map(|target| target_line(target, lang)),
    );
    head.extend(
        report
            .volume
            .as_ref()
            .map(|volume| volume_line(volume, lang)),
    );
    head.push(edge_line(&report.edge));
    let mut recent: Vec<String> = report.recent.iter().map(event_line).collect();
    let mut out = assemble(&head, &recent, lang);
    while out.len() > MAX_TEXT && !recent.is_empty() {
        recent.pop();
        out = assemble(&head, &recent, lang);
    }
    cut(&out, MAX_TEXT)
}

pub fn log_lines(report: &NetReport) -> Vec<String> {
    let env = report.env.as_ref();
    let mut lines = vec![format!(
        "[NetCheck] verdict={} hint={} trigger={} reason={} remote={} internet={} dpi={} ts={} proxy={} vpn={} call={} took={}ms",
        report.verdict.as_str(),
        report.hint.as_str(),
        report.trigger.as_str(),
        report.reason.as_deref().unwrap_or("-"),
        report.remote.as_str(),
        report.internet.as_str(),
        listed(
            env.map(|env| env.dpi.iter().map(|tool| tool.name.clone()).collect())
                .unwrap_or_default()
        ),
        env.and_then(|env| env.tcp_timestamps.as_deref())
            .unwrap_or("-"),
        yes_no(env.is_some_and(|env| env.proxy), Lang::En),
        listed(env.map(|env| env.vpn.clone()).unwrap_or_default()),
        report.call.as_deref().unwrap_or("-"),
        report.duration_ms,
    )];
    if let Some(env) = env {
        lines.push(format!("[NetCheck] {}", env_line(env, Lang::En)));
        lines.push(format!(
            "[NetCheck] {}",
            dns_line(&env.dns_servers, &report.doh)
        ));
    } else if report.probe_missing {
        lines.push(format!(
            "[NetCheck] env: {}",
            i18n_text(Lang::En, "netcheck.report_probe_missing")
        ));
    }
    lines.extend(report.targets.iter().map(|target| {
        let mut parts = target_parts(target, "=");
        if let Some(why) = summary::why(target) {
            parts.push(format!("why=\"{why}\""));
        }
        format!(
            "[NetCheck] {} {} {} {}",
            summary::name(target),
            target.host,
            if target.ok { "ok" } else { "FAIL" },
            parts.join(" ")
        )
    }));
    lines.extend(
        report
            .volume
            .as_ref()
            .map(|volume| format!("[NetCheck] {}", volume_line(volume, Lang::En))),
    );
    lines.extend(
        summary::lines(report)
            .into_iter()
            .map(|line| format!("[NetCheck] {line}")),
    );
    lines
}

fn assemble(head: &[String], recent: &[String], lang: Lang) -> String {
    let mut lines = head.to_vec();
    if !recent.is_empty() {
        lines.push(i18n_text(lang, "netcheck.report_recent"));
        lines.extend(recent.iter().cloned());
    }
    lines.join("\n")
}

fn cut(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

#[cfg(test)]
mod tests;
