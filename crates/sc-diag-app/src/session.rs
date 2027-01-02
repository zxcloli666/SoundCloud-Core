use std::collections::BTreeMap;
use std::time::Instant;

use sc_auth::Auth;
use sc_diag::diag::{Service, Session};
use sc_net::{Attempt, Tier};
use sc_settings::{SettingsHandle, StreamQuality};

pub fn requested_quality(mode: StreamQuality, premium: bool) -> &'static str {
    match mode {
        StreamQuality::Sq => "sq",
        StreamQuality::Hq => "hq",
        StreamQuality::Auto | StreamQuality::Uq => {
            if premium {
                "uq"
            } else {
                "hq"
            }
        }
    }
}

pub fn route_of(attempts: &[Attempt]) -> BTreeMap<String, String> {
    let last = |star: bool| {
        attempts
            .iter()
            .rev()
            .filter(|attempt| attempt.ok() && attempt.service == Service::Api)
            .find(|attempt| attempt.origin.starts_with("api-star") == star)
            .map_or_else(|| "unknown".to_string(), named)
    };
    BTreeMap::from([
        ("main".to_string(), last(false)),
        ("star".to_string(), last(true)),
    ])
}

pub fn snapshot(
    started: Instant,
    auth: &Auth,
    settings: &SettingsHandle,
    attempts: &[Attempt],
) -> Session {
    let premium = auth.premium();
    let quality = requested_quality(settings.get().stream_quality, premium).to_string();
    Session {
        uptime_s: started.elapsed().as_secs(),
        logged_in: auth.logged_in(),
        premium,
        quality,
        route: route_of(attempts),
    }
}

fn named(attempt: &Attempt) -> String {
    match attempt.tier {
        Tier::Direct => "direct".to_string(),
        Tier::Relay => format!("relay:{}", attempt.hop),
        Tier::Pro => format!("pro:{}", attempt.hop),
        Tier::Vpn => format!("vpn:{}", attempt.hop),
    }
}

#[cfg(test)]
mod tests {
    use sc_net::Role;

    use super::*;

    fn sample(origin: &str, tier: Tier, hop: &str, status: u16) -> Attempt {
        Attempt {
            at_ms: 1,
            trace: "a".repeat(32),
            span: "b".repeat(16),
            debug: false,
            service: Service::Api,
            method: "GET".into(),
            path: "/me".into(),
            hop: hop.into(),
            origin: origin.into(),
            tier,
            role: Role::Primary,
            source: "api",
            status,
            ms: 10,
            error: None,
            fail: None,
            bytes: 0,
        }
    }

    #[test]
    fn route_picks_last_ok_api_attempt_per_origin() {
        let attempts = vec![
            sample("api.scnative.dev", Tier::Relay, "r2", 200),
            sample("api.scnative.dev", Tier::Direct, "direct", 502),
            sample("api-star.scnative.dev", Tier::Pro, "p1", 200),
        ];
        let route = route_of(&attempts);
        assert_eq!(route.get("main").map(String::as_str), Some("relay:r2"));
        assert_eq!(route.get("star").map(String::as_str), Some("pro:p1"));
    }

    #[test]
    fn quality_follows_premium_and_setting() {
        assert_eq!(requested_quality(StreamQuality::Sq, true), "sq");
        assert_eq!(requested_quality(StreamQuality::Hq, true), "hq");
        assert_eq!(requested_quality(StreamQuality::Auto, false), "hq");
        assert_eq!(requested_quality(StreamQuality::Auto, true), "uq");
        assert_eq!(requested_quality(StreamQuality::Uq, false), "hq");
        assert_eq!(requested_quality(StreamQuality::Uq, true), "uq");
    }
}
