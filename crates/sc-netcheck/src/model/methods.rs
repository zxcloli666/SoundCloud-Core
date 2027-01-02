use super::env::{ServiceInfo, ServiceState};
use super::probe::{DnsAnswer, PhaseProbe, RelayRoute};
use super::report::{
    DnsState, Hint, Internet, Remote, TargetCheck, TargetId, Tone, Trigger, Verdict,
};

impl TargetId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Relay => "relay",
            Self::Pro => "pro",
            Self::Images => "images",
            Self::Call => "call",
            Self::SoundCloud => "soundcloud",
            Self::Vpn => "vpn",
        }
    }
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Checking => "checking",
            Self::Ok => "ok",
            Self::BackupDown => "backup-down",
            Self::Partial => "partial",
            Self::RelayOnly => "relay-only",
            Self::Cut => "cut",
            Self::Dns => "dns",
            Self::DnsFailed => "dns-failed",
            Self::Reset => "reset",
            Self::Timeout => "timeout",
            Self::Cert => "cert",
            Self::Down => "down",
            Self::Offline => "offline",
            Self::Unknown => "unknown",
        }
    }
}

impl Hint {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Zapret => "zapret",
            Self::ZapretTimestamps => "zapret-timestamps",
            Self::ZapretCut => "zapret-cut",
        }
    }
}

impl Remote {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
            Self::Unknown => "unknown",
        }
    }
}

impl Internet {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::Offline => "offline",
            Self::Unknown => "unknown",
        }
    }
}

impl Trigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Auto => "auto",
        }
    }
}

impl ServiceState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::StartPending => "start-pending",
            Self::StopPending => "stop-pending",
            Self::Running => "running",
            Self::ContinuePending => "continue-pending",
            Self::PausePending => "pause-pending",
            Self::Paused => "paused",
        }
    }

    pub fn is_running(self) -> bool {
        matches!(
            self,
            Self::Running | Self::StartPending | Self::ContinuePending
        )
    }
}

impl ServiceInfo {
    pub fn is_running(&self) -> bool {
        self.state.is_some_and(ServiceState::is_running)
    }
}

impl TargetCheck {
    pub fn pending(id: TargetId, node: Option<String>, host: String) -> Self {
        Self {
            id,
            node,
            host,
            proxied: false,
            system: DnsAnswer::default(),
            doh: None,
            dns: DnsState::Unchecked,
            probe: None,
            doh_probe: None,
            app: None,
            ok: false,
            cells: [Tone::Pending; 4],
            total_ms: None,
            volume: None,
            route: None,
            vpn: None,
        }
    }

    pub fn carries(&self, service: &str) -> bool {
        self.ok
            && self
                .route
                .as_ref()
                .is_some_and(|route| route.carries(service))
    }
}

impl PhaseProbe {
    pub fn passed(&self) -> bool {
        self.fail.is_none() && self.status.is_some_and(|status| status < 500)
    }
}

impl RelayRoute {
    pub fn carries(&self, service: &str) -> bool {
        self.services
            .iter()
            .any(|route| route.service == service && route.probe.ok)
    }

    pub fn carries_all(&self) -> bool {
        !self.services.is_empty() && self.services.iter().all(|route| route.probe.ok)
    }
}
