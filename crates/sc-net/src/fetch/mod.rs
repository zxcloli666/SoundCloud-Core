mod exchange;
mod headers;
mod routed;
mod types;

use std::time::Duration;

use wreq::http2::Http2Options;
use wreq::redirect::Policy;

use crate::pace::Pace;

#[cfg(test)]
use self::exchange::exchange;
pub(crate) use self::exchange::perform;
pub use self::headers::outgoing;
pub(crate) use self::routed::perform_routed;
pub use self::types::{
    FetchRequest, FetchResponse, Head, NetFailure, NetKind, Route, frame, net_kind,
};

pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const PING_TIMEOUT: Duration = Duration::from_secs(5);
pub(crate) const IDLE_PER_HOST: usize = 8;
const MAX_REDIRECTS: usize = 10;

pub fn configured(builder: wreq::ClientBuilder) -> wreq::ClientBuilder {
    builder
        .redirect(Policy::limited(MAX_REDIRECTS))
        .pool_max_idle_per_host(IDLE_PER_HOST)
        .connect_timeout(CONNECT_TIMEOUT)
}

pub fn pinging(mut emulation: wreq::Emulation, pace: Pace) -> wreq::Emulation {
    if let Some(http2) = emulation.http2_options.as_mut() {
        ping(http2, pace);
    }
    emulation
}

pub(crate) fn ping(http2: &mut Http2Options, pace: Pace) {
    http2.keep_alive_interval = Some(pace.silence());
    http2.keep_alive_timeout = PING_TIMEOUT;
    http2.keep_alive_while_idle = false;
}

#[cfg(test)]
#[path = "../fetch_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../fetch_h2_tests.rs"]
mod h2_tests;

#[cfg(all(test, target_os = "linux"))]
#[path = "../nodelay_tests.rs"]
mod nodelay_tests;
