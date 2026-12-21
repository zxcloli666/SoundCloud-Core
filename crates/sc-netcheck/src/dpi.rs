use std::net::IpAddr;

use sc_i18n::{Lang, text, text_with};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::manual::{Os, fix_command};
use crate::model::{EnvInfo, Hint, ServiceState, Verdict};

pub const EXCLUDED_DOMAINS: [&str; 2] = ["scnative.dev", "getsoundcloud.app"];

const FLOWSEAL: [&str; 5] = ["winws", "winws2", "zapret", "winws1", "discordfix_zapret"];
const ZAPRET: [&str; 4] = ["nfqws", "nfqws2", "tpws", "dvtws"];
const GOODBYEDPI: &str = "goodbyedpi";
const SERVICE_DISABLED: u32 = 4;
const DRIVER_PREFIX: &str = "windivert";
const FALLBACK_NAME: &str = "zapret";
const FLOWSEAL_IPSET_EXCLUDE: &str = "lists/ipset-exclude-user.txt";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum DpiKind {
    Flowseal,
    Zapret,
    Goodbyedpi,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct ExcludeList {
    pub file: Option<String>,
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct DpiAdvice {
    pub name: String,
    pub kind: DpiKind,
    pub lists: Vec<ExcludeList>,
    pub apply: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct CutPlan {
    pub lead: String,
    pub steps: Vec<String>,
    pub domains: Vec<String>,
    pub addrs_list: Option<ExcludeList>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct VerdictText {
    pub title: String,
    pub hint: String,
}

fn kind_of(name: &str, os: Os) -> DpiKind {
    let lower = name.to_ascii_lowercase();
    if lower == GOODBYEDPI {
        return DpiKind::Goodbyedpi;
    }
    if os == Os::Windows {
        if FLOWSEAL.contains(&lower.as_str()) {
            DpiKind::Flowseal
        } else {
            DpiKind::Other
        }
    } else if ZAPRET.contains(&lower.as_str()) {
        DpiKind::Zapret
    } else {
        DpiKind::Other
    }
}

fn tool_names(env: Option<&EnvInfo>) -> Vec<&str> {
    let Some(env) = env else {
        return Vec::new();
    };
    if !env.dpi.is_empty() {
        return env.dpi.iter().map(|tool| tool.name.as_str()).collect();
    }
    let running: Vec<&str> = env
        .services
        .iter()
        .filter(|service| service.is_running())
        .map(|service| service.name.as_str())
        .filter(|name| !name.to_ascii_lowercase().starts_with(DRIVER_PREFIX))
        .collect();
    if !running.is_empty() {
        return running;
    }
    env.services
        .iter()
        .filter(|service| {
            service.state != Some(ServiceState::Stopped) && service.start != Some(SERVICE_DISABLED)
        })
        .map(|service| service.name.as_str())
        .filter(|name| !name.to_ascii_lowercase().starts_with(DRIVER_PREFIX))
        .collect()
}

fn zapret_dir<'a>(env: Option<&'a EnvInfo>, name: &str) -> &'a str {
    let configured = env
        .and_then(|env| env.zapret_config.as_ref())
        .and_then(|config| {
            let path = config.path.as_str();
            if path == "/opt/zapret/config" {
                Some("/opt/zapret")
            } else if path == "/opt/zapret2/config" {
                Some("/opt/zapret2")
            } else {
                None
            }
        });
    configured.unwrap_or_else(|| {
        if name.eq_ignore_ascii_case("nfqws2") {
            "/opt/zapret2"
        } else {
            "/opt/zapret"
        }
    })
}

pub fn dpi_advice(env: Option<&EnvInfo>, addrs: &[IpAddr], os: Os) -> DpiAdvice {
    let names = tool_names(env);
    let name = names
        .iter()
        .copied()
        .find(|tool| kind_of(tool, os) != DpiKind::Other)
        .or_else(|| names.first().copied())
        .unwrap_or(FALLBACK_NAME);
    let kind = kind_of(name, os);
    let domains: Vec<String> = EXCLUDED_DOMAINS
        .iter()
        .map(|domain| (*domain).to_string())
        .collect();
    let addr_lines: Vec<String> = addrs.iter().map(IpAddr::to_string).collect();
    match kind {
        DpiKind::Flowseal => {
            let mut lists = vec![ExcludeList {
                file: Some("lists/list-exclude-user.txt".to_string()),
                lines: domains,
            }];
            if !addr_lines.is_empty() {
                lists.push(ExcludeList {
                    file: Some(FLOWSEAL_IPSET_EXCLUDE.to_string()),
                    lines: addr_lines,
                });
            }
            DpiAdvice {
                name: name.to_string(),
                kind,
                lists,
                apply: None,
            }
        }
        DpiKind::Zapret => {
            let dir = zapret_dir(env, name);
            let mut lines = domains;
            lines.extend(addr_lines);
            DpiAdvice {
                name: name.to_string(),
                kind,
                lists: vec![ExcludeList {
                    file: Some(format!("{dir}/ipset/zapret-hosts-user-exclude.txt")),
                    lines,
                }],
                apply: Some(format!("sudo {dir}/ipset/get_exclude.sh")),
            }
        }
        DpiKind::Goodbyedpi => DpiAdvice {
            name: name.to_string(),
            kind,
            lists: Vec::new(),
            apply: None,
        },
        DpiKind::Other => DpiAdvice {
            name: name.to_string(),
            kind,
            lists: vec![ExcludeList {
                file: None,
                lines: domains,
            }],
            apply: None,
        },
    }
}

pub fn exclude_list(advice: &DpiAdvice) -> Option<&str> {
    advice.lists.first().and_then(|list| list.file.as_deref())
}

pub fn addrs_list(advice: &DpiAdvice) -> Option<&str> {
    match advice.kind {
        DpiKind::Flowseal => Some(FLOWSEAL_IPSET_EXCLUDE),
        DpiKind::Zapret => exclude_list(advice),
        DpiKind::Goodbyedpi | DpiKind::Other => None,
    }
}

pub fn bypass_list(advice: &DpiAdvice, env: Option<&EnvInfo>) -> Option<String> {
    match advice.kind {
        DpiKind::Flowseal => Some("lists/list-general-user.txt".to_string()),
        DpiKind::Zapret => Some(format!(
            "{}/ipset/zapret-hosts-user.txt",
            zapret_dir(env, &advice.name)
        )),
        DpiKind::Goodbyedpi | DpiKind::Other => None,
    }
}

pub fn shown_name(advice: &DpiAdvice) -> &str {
    match advice.kind {
        DpiKind::Flowseal | DpiKind::Zapret => FALLBACK_NAME,
        DpiKind::Goodbyedpi | DpiKind::Other => &advice.name,
    }
}

pub fn advice_text(lang: Lang, advice: &DpiAdvice) -> String {
    let follow_key = match advice.kind {
        DpiKind::Flowseal => "netcheck.hint_lists",
        DpiKind::Zapret => "netcheck.hint_exclude",
        DpiKind::Goodbyedpi => "netcheck.hint_blacklist",
        DpiKind::Other => "netcheck.hint_domains",
    };
    format!(
        "{} {}",
        text_with(lang, "netcheck.hint_dpi", &[("name", &advice.name)]),
        text(lang, follow_key)
    )
}

pub fn cut_plan(
    lang: Lang,
    env: Option<&EnvInfo>,
    addrs: &[IpAddr],
    os: Os,
    running: bool,
    backups: bool,
) -> CutPlan {
    let advice = dpi_advice(env, addrs, os);
    let name = shown_name(&advice);
    let exclude = exclude_list(&advice)
        .map(str::to_string)
        .unwrap_or_else(|| text(lang, "netcheck.cut_exclude_any"));
    let bypass = bypass_list(&advice, env).unwrap_or_else(|| text(lang, "netcheck.cut_bypass_any"));
    let addrs_file = (running && !addrs.is_empty())
        .then(|| addrs_list(&advice).map(str::to_string))
        .flatten();
    let lead = text(
        lang,
        if backups {
            "netcheck.cut_lead_backups"
        } else {
            "netcheck.cut_lead_alone"
        },
    );
    let steps = if running {
        vec![
            text_with(lang, "netcheck.cut_off", &[("name", name)]),
            text_with(
                lang,
                "netcheck.cut_exclude",
                &[("name", name), ("file", &exclude)],
            ),
            text_with(
                lang,
                "netcheck.cut_bypass",
                &[("name", name), ("file", &bypass)],
            ),
            text(lang, "netcheck.cut_vpn"),
        ]
    } else {
        vec![
            text_with(lang, "netcheck.cut_bypass_idle", &[("file", &bypass)]),
            text(lang, "netcheck.cut_vpn_idle"),
        ]
    };
    CutPlan {
        lead,
        steps,
        domains: vec!["scnative.dev".to_string()],
        addrs_list: addrs_file.map(|file| ExcludeList {
            file: Some(file),
            lines: addrs.iter().map(IpAddr::to_string).collect(),
        }),
    }
}

pub fn verdict_text(lang: Lang, verdict: Verdict) -> VerdictText {
    if verdict == Verdict::Checking {
        return VerdictText {
            title: text(lang, "netcheck.checking"),
            hint: String::new(),
        };
    }
    let key = match verdict {
        Verdict::Ok => "ok",
        Verdict::BackupDown => "backup_down",
        Verdict::Partial => "partial",
        Verdict::RelayOnly => "relay_only",
        Verdict::Cut => "cut",
        Verdict::Dns => "dns",
        Verdict::DnsFailed => "dns_failed",
        Verdict::Reset => "reset",
        Verdict::Timeout => "timeout",
        Verdict::Cert => "cert",
        Verdict::Down => "down",
        Verdict::Offline => "offline",
        Verdict::Unknown | Verdict::Checking => "unknown",
    };
    VerdictText {
        title: text(lang, &format!("netcheck.verdict_{key}_title")),
        hint: text(lang, &format!("netcheck.verdict_{key}_hint")),
    }
}

pub fn hint_text(
    lang: Lang,
    verdict: Verdict,
    hint: Hint,
    broken: bool,
    env: Option<&EnvInfo>,
    addrs: &[IpAddr],
    os: Os,
) -> String {
    if broken {
        return text(lang, "netcheck.failed_hint");
    }
    if hint == Hint::ZapretTimestamps && fix_command(os).is_some() {
        return text(lang, "netcheck.hint_zapret_timestamps");
    }
    if hint != Hint::None && verdict != Verdict::Cut {
        let advice = dpi_advice(env, addrs, os);
        return advice_text(lang, &advice);
    }
    verdict_text(lang, verdict).hint
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::net::IpAddr;

    use sc_i18n::Lang;

    use super::{
        DpiKind, addrs_list, advice_text, bypass_list, cut_plan, dpi_advice, exclude_list,
        hint_text, shown_name, verdict_text,
    };
    use crate::manual::Os;
    use crate::model::{DpiTool, EnvInfo, Hint, ServiceInfo, ServiceState, Verdict, ZapretConfig};

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn flowseal_on_windows_uses_user_exclude_and_ipset_lists() {
        let env = EnvInfo {
            dpi: vec![DpiTool {
                name: "winws".to_string(),
                args: None,
            }],
            ..EnvInfo::default()
        };
        let addrs = [ip("188.165.221.195")];
        let advice = dpi_advice(Some(&env), &addrs, Os::Windows);
        assert_eq!(advice.kind, DpiKind::Flowseal);
        assert_eq!(shown_name(&advice), "zapret");
        assert_eq!(exclude_list(&advice), Some("lists/list-exclude-user.txt"));
        assert_eq!(addrs_list(&advice), Some("lists/ipset-exclude-user.txt"));
        assert_eq!(
            bypass_list(&advice, Some(&env)).as_deref(),
            Some("lists/list-general-user.txt")
        );
        assert_eq!(advice.lists.len(), 2);
        assert_eq!(advice.apply, None);
    }

    #[test]
    fn linux_zapret_picks_v2_dir_and_apply_script() {
        let env = EnvInfo {
            dpi: vec![DpiTool {
                name: "nfqws2".to_string(),
                args: None,
            }],
            zapret_config: Some(ZapretConfig {
                path: "/opt/zapret2/config".to_string(),
                values: BTreeMap::new(),
            }),
            ..EnvInfo::default()
        };
        let addrs = [ip("188.165.221.195")];
        let advice = dpi_advice(Some(&env), &addrs, Os::Linux);
        assert_eq!(advice.kind, DpiKind::Zapret);
        assert_eq!(
            exclude_list(&advice),
            Some("/opt/zapret2/ipset/zapret-hosts-user-exclude.txt")
        );
        assert_eq!(
            addrs_list(&advice),
            Some("/opt/zapret2/ipset/zapret-hosts-user-exclude.txt")
        );
        assert_eq!(
            bypass_list(&advice, Some(&env)).as_deref(),
            Some("/opt/zapret2/ipset/zapret-hosts-user.txt")
        );
        assert_eq!(
            advice.apply.as_deref(),
            Some("sudo /opt/zapret2/ipset/get_exclude.sh")
        );
        assert_eq!(advice.lists[0].lines.len(), 3);
    }

    #[test]
    fn service_matching_is_case_insensitive_and_skips_drivers_and_disabled() {
        let env = EnvInfo {
            services: vec![
                ServiceInfo {
                    name: "WinDivert14".to_string(),
                    start: Some(3),
                    ..ServiceInfo::default()
                },
                ServiceInfo {
                    name: "zapret".to_string(),
                    start: Some(4),
                    ..ServiceInfo::default()
                },
                ServiceInfo {
                    name: "GoodbyeDPI".to_string(),
                    start: Some(2),
                    ..ServiceInfo::default()
                },
            ],
            ..EnvInfo::default()
        };
        let advice = dpi_advice(Some(&env), &[], Os::Windows);
        assert_eq!(advice.kind, DpiKind::Goodbyedpi);
        assert!(advice.lists.is_empty());
        assert_eq!(shown_name(&advice), "GoodbyeDPI");
    }

    #[test]
    fn running_service_beats_stopped_service_even_when_start_is_disabled() {
        let env = EnvInfo {
            services: vec![
                ServiceInfo {
                    name: "GoodbyeDPI".to_string(),
                    start: Some(2),
                    state: Some(ServiceState::Stopped),
                    ..ServiceInfo::default()
                },
                ServiceInfo {
                    name: "zapret".to_string(),
                    start: Some(4),
                    state: Some(ServiceState::Running),
                    ..ServiceInfo::default()
                },
            ],
            ..EnvInfo::default()
        };
        let advice = dpi_advice(Some(&env), &[], Os::Windows);
        assert_eq!(advice.kind, DpiKind::Flowseal);
        assert_eq!(shown_name(&advice), "zapret");
    }

    #[test]
    fn cut_plan_and_verdict_hints_localize_in_all_languages() {
        let env = EnvInfo {
            dpi: vec![DpiTool {
                name: "winws".to_string(),
                args: None,
            }],
            ..EnvInfo::default()
        };
        let addrs = [ip("188.165.221.195")];
        for lang in Lang::ALL {
            let plan = cut_plan(lang, Some(&env), &addrs, Os::Windows, true, false);
            assert_eq!(plan.steps.len(), 4);
            assert!(plan.addrs_list.is_some());
            let idle = cut_plan(lang, None, &[], Os::Linux, false, true);
            assert_eq!(idle.steps.len(), 2);
            assert!(idle.addrs_list.is_none());
            let vt = verdict_text(lang, Verdict::Reset);
            assert!(!vt.title.is_empty());
            assert!(!vt.hint.is_empty());
            let ts = hint_text(
                lang,
                Verdict::Reset,
                Hint::ZapretTimestamps,
                false,
                Some(&env),
                &addrs,
                Os::Windows,
            );
            assert!(!ts.is_empty());
            let adv = advice_text(lang, &dpi_advice(Some(&env), &addrs, Os::Windows));
            assert!(adv.contains("winws"));
        }
    }
}
