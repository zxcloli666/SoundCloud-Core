pub(crate) mod book;
mod degraded;
mod edge_probe;
mod internet;
mod marks;
mod probe;
mod remote;

use serde::Serialize;
use ts_rs::TS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum HostVerdict {
    Unknown,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum NetVerdict {
    Unknown,
    Online,
    NoInternet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Failover {
    None,
    StarActive,
    StarOffer,
    AllDown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct Hosts {
    pub main: HostVerdict,
    pub star: HostVerdict,
    pub net: NetVerdict,
    pub remote: HostVerdict,
    pub route_blocked: bool,
    pub main_degraded: bool,
    pub reachable: bool,
    pub offline_bypass: bool,
    pub offline: bool,
    pub probing: bool,
    pub incident: u32,
    pub modal_dismissed: bool,
    pub banner_dismissed: bool,
    pub failover: Failover,
}

#[derive(Clone, Copy)]
pub(crate) struct Gates {
    pub premium: bool,
    pub session: bool,
    pub main_degraded: bool,
    pub offline_bypass: bool,
}

pub(crate) fn failover(
    main: HostVerdict,
    star: HostVerdict,
    net: NetVerdict,
    gates: Gates,
) -> Failover {
    let served = gates.premium && gates.session;
    if gates.offline_bypass || net == NetVerdict::NoInternet {
        return Failover::None;
    }
    if main != HostVerdict::Down {
        return if gates.main_degraded && served && star != HostVerdict::Down {
            Failover::StarActive
        } else {
            Failover::None
        };
    }
    match star {
        HostVerdict::Up if served => Failover::StarActive,
        HostVerdict::Up => Failover::StarOffer,
        HostVerdict::Down => Failover::AllDown,
        HostVerdict::Unknown => Failover::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use HostVerdict::{Down, Unknown, Up};
    use NetVerdict::{NoInternet, Online};

    fn gates(premium: bool, session: bool, main_degraded: bool) -> Gates {
        Gates {
            premium,
            session,
            main_degraded,
            offline_bypass: false,
        }
    }

    #[test]
    fn offline_bypass_suppresses_failover() {
        let bypass = Gates {
            offline_bypass: true,
            ..gates(false, false, false)
        };
        assert_eq!(failover(Down, Down, Online, bypass), Failover::None);
        assert_eq!(failover(Down, Up, Online, bypass), Failover::None);
    }

    #[test]
    fn a_live_main_shows_nothing() {
        assert_eq!(
            failover(Up, Up, Online, gates(true, true, false)),
            Failover::None
        );
        assert_eq!(
            failover(Unknown, Down, Online, gates(true, true, false)),
            Failover::None
        );
    }

    #[test]
    fn a_degraded_main_tells_premium_it_is_on_star() {
        assert_eq!(
            failover(Up, Up, Online, gates(true, true, true)),
            Failover::StarActive
        );
        assert_eq!(
            failover(Up, Unknown, Online, gates(true, true, true)),
            Failover::StarActive
        );
        assert_eq!(
            failover(Up, Down, Online, gates(true, true, true)),
            Failover::None
        );
        assert_eq!(
            failover(Up, Up, Online, gates(false, true, true)),
            Failover::None
        );
        assert_eq!(
            failover(Up, Up, Online, gates(true, false, true)),
            Failover::None
        );
    }

    #[test]
    fn a_dead_main_offers_star_or_reports_all_down() {
        assert_eq!(
            failover(Down, Up, Online, gates(true, true, false)),
            Failover::StarActive
        );
        assert_eq!(
            failover(Down, Up, Online, gates(false, true, false)),
            Failover::StarOffer
        );
        assert_eq!(
            failover(Down, Up, Online, gates(true, false, false)),
            Failover::StarOffer
        );
        assert_eq!(
            failover(Down, Down, Online, gates(true, true, false)),
            Failover::AllDown
        );
    }

    #[test]
    fn an_early_unknown_star_or_no_internet_shows_nothing() {
        assert_eq!(
            failover(Down, Unknown, Online, gates(true, true, false)),
            Failover::None
        );
        assert_eq!(
            failover(Down, Down, NoInternet, gates(true, true, false)),
            Failover::None
        );
    }
}
