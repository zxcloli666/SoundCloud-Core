use std::sync::Arc;
use std::time::Duration;

use crate::dns::Fallback;
use crate::fetch;
use crate::pace::Pace;
use crate::system_proxy::{self, SystemProxy};
use crate::vpn::{VpnLayer, VpnManager};

const MEDIA_CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const MEDIA_READ_TIMEOUT: Duration = Duration::from_secs(30);

pub(super) fn build_fetch_client(
    fingerprint: Option<&str>,
    user_agent: &str,
    pace: Pace,
    idle: usize,
    dns: &Fallback,
    proxy: Option<&Arc<dyn SystemProxy>>,
    vpn: Option<&VpnManager>,
) -> Result<wreq::Client, wreq::Error> {
    let (_, emulation) = sc_fingerprint::emulation(fingerprint);
    let builder = sc_fingerprint::from_emulation(fetch::pinging(emulation, pace));
    let mut builder = fetch::configured(system_proxy::follow(builder, dns, proxy))
        .pool_max_idle_per_host(idle);
    if let Some(vpn) = vpn {
        builder = builder.layer(VpnLayer::new(vpn.clone(), Some(user_agent), true));
    }
    builder.build()
}

pub(super) fn build_media_client(
    fingerprint: Option<&str>,
    user_agent: &str,
    dns: &Fallback,
    proxy: Option<&Arc<dyn SystemProxy>>,
    vpn: &VpnManager,
) -> Result<wreq::Client, wreq::Error> {
    let (_, emulation) = sc_fingerprint::emulation(fingerprint);
    let builder = sc_fingerprint::from_emulation(fetch::pinging(emulation, Pace::Patient));
    system_proxy::follow(builder, dns, proxy)
        .connect_timeout(MEDIA_CONNECT_TIMEOUT)
        .read_timeout(MEDIA_READ_TIMEOUT)
        .layer(VpnLayer::new(vpn.clone(), Some(user_agent), true))
        .build()
}
