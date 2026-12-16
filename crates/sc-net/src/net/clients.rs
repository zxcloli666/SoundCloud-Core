use std::sync::Arc;
use std::time::Duration;

use crate::dns::Fallback;
use crate::fetch;
use crate::pace::Pace;
use crate::system_proxy::{self, SystemProxy};

const MEDIA_CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const MEDIA_READ_TIMEOUT: Duration = Duration::from_secs(30);

pub(super) fn build_fetch_client(
    fingerprint: Option<&str>,
    pace: Pace,
    idle: usize,
    dns: &Fallback,
    proxy: Option<&Arc<dyn SystemProxy>>,
) -> Result<wreq::Client, wreq::Error> {
    let (_, emulation) = sc_fingerprint::emulation(fingerprint);
    let builder = sc_fingerprint::from_emulation(fetch::pinging(emulation, pace));
    fetch::configured(system_proxy::follow(builder, dns, proxy))
        .pool_max_idle_per_host(idle)
        .build()
}

pub(super) fn build_media_client(
    fingerprint: Option<&str>,
    dns: &Fallback,
    proxy: Option<&Arc<dyn SystemProxy>>,
) -> Result<wreq::Client, wreq::Error> {
    let (_, emulation) = sc_fingerprint::emulation(fingerprint);
    let builder = sc_fingerprint::from_emulation(fetch::pinging(emulation, Pace::Patient));
    system_proxy::follow(builder, dns, proxy)
        .connect_timeout(MEDIA_CONNECT_TIMEOUT)
        .read_timeout(MEDIA_READ_TIMEOUT)
        .build()
}
