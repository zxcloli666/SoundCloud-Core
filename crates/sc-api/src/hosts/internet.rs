use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use sc_net::Head;

use super::NetVerdict;
use crate::api::{Api, Beacon};

impl Api {
    pub(crate) async fn check_internet(&self) -> NetVerdict {
        let mut checks: FuturesUnordered<_> = self
            .0
            .endpoints
            .beacons
            .iter()
            .map(|beacon| self.beacon(beacon))
            .collect();
        while let Some(answered) = checks.next().await {
            if answered {
                return NetVerdict::Online;
            }
        }
        NetVerdict::NoInternet
    }

    async fn beacon(&self, beacon: &Beacon) -> bool {
        let response = self
            .0
            .net
            .fetch(self.get(&beacon.url, self.0.probe_timing.internet_timeout))
            .await;
        match response.head {
            Head::Answer { status, .. } => {
                status == beacon.status && response.body.starts_with(beacon.body_starts.as_bytes())
            }
            Head::Failed { .. } => false,
        }
    }
}
