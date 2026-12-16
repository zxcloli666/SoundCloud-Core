use std::time::Duration;

use sc_net::{Asked, Head};
use serde_json::Value;
use tokio::time::Instant;

use super::HostVerdict;
use crate::api::Api;

const CACHE: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Status {
    pub main: HostVerdict,
    pub playback_down: bool,
}

impl Api {
    pub(crate) async fn remote(&self) -> HostVerdict {
        self.status().await.main
    }

    pub async fn playback_down(&self) -> bool {
        let status = self.status().await;
        status.playback_down || status.main == HostVerdict::Down
    }

    async fn status(&self) -> Status {
        let cached = self.book().remote_cache;
        if let Some((at, status)) = cached
            && at.elapsed() < CACHE
        {
            return status;
        }
        let status = status_of(self.status_page().await.as_ref());
        self.book().remote_cache = Some((Instant::now(), status));
        status
    }

    async fn status_page(&self) -> Option<Value> {
        let timeout = self.0.probe_timing.remote_timeout;
        let url = &self.0.endpoints.status;
        let response = self.0.net.fetch(self.get(url, timeout)).await;
        if let Head::Answer { status, .. } = response.head
            && let Some(payload) = payload_of(status, &response.body)
        {
            return Some(payload);
        }
        for host in self.0.net.edge().pro_hosts() {
            let asked = Asked {
                method: "GET".to_string(),
                url: url.clone(),
                headers: Vec::new(),
                body: None,
            };
            let answer = tokio::time::timeout(timeout, self.0.net.pro().whole(&host, asked)).await;
            if let Ok(Ok((status, body))) = answer
                && let Some(payload) = payload_of(status, &body)
            {
                return Some(payload);
            }
        }
        None
    }
}

fn payload_of(status: u16, body: &[u8]) -> Option<Value> {
    if !(200..300).contains(&status) {
        return None;
    }
    serde_json::from_slice(body).ok()
}

fn status_of(payload: Option<&Value>) -> Status {
    let role = |name: &str| {
        payload
            .and_then(|payload| payload.get("roles"))
            .and_then(|roles| roles.get(name))
            .and_then(Value::as_str)
    };
    Status {
        main: match role("main") {
            Some("operational" | "degraded") => HostVerdict::Up,
            Some("down") => HostVerdict::Down,
            _ => HostVerdict::Unknown,
        },
        playback_down: matches!(role("playback"), Some("degraded" | "down")),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_status_page_role_of_main_becomes_the_remote_verdict() {
        let of = |role: &str| status_of(Some(&json!({ "roles": { "main": role } }))).main;
        assert_eq!(of("operational"), HostVerdict::Up);
        assert_eq!(of("degraded"), HostVerdict::Up);
        assert_eq!(of("down"), HostVerdict::Down);
        assert_eq!(of("maintenance"), HostVerdict::Unknown);
        assert_eq!(
            status_of(Some(&json!({ "roles": {} }))).main,
            HostVerdict::Unknown
        );
        assert_eq!(status_of(None).main, HostVerdict::Unknown);
    }

    #[test]
    fn a_degraded_or_down_playback_role_means_the_playback_servers_are_down() {
        let of = |role: &str| status_of(Some(&json!({ "roles": { "playback": role } })));
        assert!(of("degraded").playback_down);
        assert!(of("down").playback_down);
        assert!(!of("operational").playback_down);
        assert!(!status_of(None).playback_down);
    }

    #[test]
    fn only_a_successful_json_answer_counts() {
        assert!(payload_of(200, br#"{"roles":{}}"#).is_some());
        assert!(payload_of(503, br#"{"roles":{}}"#).is_none());
        assert!(payload_of(200, b"<html>").is_none());
    }
}
