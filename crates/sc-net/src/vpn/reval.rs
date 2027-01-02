use std::time::Duration;

use tokio::runtime::Handle;
use tokio::task::AbortHandle;

use super::manager::VpnManager;
use super::types::VpnBypass;
use crate::edge::Edge;

const REVAL_TICK: Duration = Duration::from_secs(60);
const RELAY_PROBE_TIMEOUT: Duration = Duration::from_secs(5);

pub(crate) fn spawn_revalidator(
    runtime: &Handle,
    vpn: VpnManager,
    edge: Edge,
    probe_client: wreq::Client,
) -> AbortHandle {
    runtime
        .spawn(async move {
            let mut ticker = tokio::time::interval(REVAL_TICK);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            ticker.tick().await;
            loop {
                ticker.tick().await;
                if !vpn.is_active() {
                    continue;
                }
                if probe_relays_recovered(&probe_client, &edge).await {
                    tracing::info!("[VPN] relays recovered, dropping off Tier::Vpn");
                    edge.unpin_vpn("relay recovered");
                    vpn.set_active(false);
                    continue;
                }
                let probe_host = edge.primary_relay_host("health");
                if vpn.probe_higher_priority(&probe_host, 443).await {
                    tracing::info!("[VPN] climbed back to higher-priority VPN server");
                }
            }
        })
        .abort_handle()
}

pub(crate) async fn probe_relays_recovered(client: &wreq::Client, edge: &Edge) -> bool {
    for host in edge.relay_hosts("health").into_iter().take(2) {
        let url = format!("https://{host}/health");
        let Ok(mut req) = client.get(&url).timeout(RELAY_PROBE_TIMEOUT).build() else {
            continue;
        };
        req.extensions_mut().insert(VpnBypass);
        if client
            .execute(req)
            .await
            .is_ok_and(|resp| resp.status().is_success())
        {
            return true;
        }
    }
    false
}
