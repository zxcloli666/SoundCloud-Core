#![allow(dead_code)]

use std::time::Duration;

use sc_api::testing::{Server, endpoints, net};
use sc_api::{Api, ApiEvent, Hosts, ProbeTiming, Session};
use sc_net::Net;
use tempfile::TempDir;
use tokio::sync::broadcast::Receiver;

pub struct Rig {
    pub dir: TempDir,
    pub net: Net,
    pub api: Api,
}

pub async fn rig(main: &Server, star: &Server) -> Rig {
    let status = Server::closed().await;
    rig_at(&main.base, &star.base, &status)
}

pub fn rig_at(main: &str, star: &str, status: &str) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let net = net(dir.path());
    let timing = ProbeTiming {
        hop_timeout: Duration::from_millis(200),
        confirm_delay: Duration::from_millis(50),
        internet_timeout: Duration::from_millis(200),
        remote_timeout: Duration::from_millis(200),
    };
    let api = Api::with_probe_timing(net.clone(), endpoints(main, star, status), timing);
    Rig { dir, net, api }
}

pub fn session(premium: bool) -> Option<Session> {
    Some(Session {
        token: if premium { "star-token" } else { "free-token" }.to_string(),
        premium,
    })
}

pub fn drain(events: &mut Receiver<ApiEvent>) -> Vec<ApiEvent> {
    std::iter::from_fn(|| events.try_recv().ok()).collect()
}

pub async fn until(api: &Api, check: impl FnMut(&Hosts) -> bool) -> Hosts {
    let mut hosts = api.hosts();
    tokio::time::timeout(Duration::from_secs(15), hosts.wait_for(check))
        .await
        .expect("hosts never reached the expected state")
        .unwrap()
        .clone()
}
