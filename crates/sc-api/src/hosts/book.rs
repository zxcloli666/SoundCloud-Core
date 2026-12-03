use std::time::Duration;

use tokio::task::AbortHandle;
use tokio::time::Instant;

use super::degraded::Degraded;
use super::remote::Status;
use super::{Gates, HostVerdict, Hosts, NetVerdict, failover};
use crate::api::Session;
use crate::route::{Facts, Host};
use crate::window::Window;

const COOLDOWN: Duration = Duration::from_secs(30);
const TIMEOUT_WINDOW: Duration = Duration::from_secs(30);
const MODAL_RESHOW_SUPPRESS: Duration = Duration::from_secs(600);

pub(crate) struct Book {
    pub main: HostVerdict,
    pub star: HostVerdict,
    pub net: NetVerdict,
    pub remote: HostVerdict,
    pub route_blocked: bool,
    pub reachable: bool,
    pub offline_bypass: bool,
    pub probing: bool,
    pub incident: u32,
    pub modal_dismissed: bool,
    pub banner_dismissed: bool,
    pub modal_dismissed_at: Option<Instant>,
    pub cooling: [Option<Instant>; 2],
    pub degraded: Degraded,
    pub degraded_watched: bool,
    pub timeouts: Window,
    pub last_run: Option<Instant>,
    pub trailing: bool,
    pub alive_gen: u64,
    pub recheck: Option<AbortHandle>,
    pub offline_check: bool,
    pub auto_check_at: Option<Instant>,
    pub remote_cache: Option<(Instant, Status)>,
}

impl Drop for Book {
    fn drop(&mut self) {
        if let Some(recheck) = self.recheck.take() {
            recheck.abort();
        }
    }
}

impl Default for Book {
    fn default() -> Self {
        Self {
            main: HostVerdict::Unknown,
            star: HostVerdict::Unknown,
            net: NetVerdict::Unknown,
            remote: HostVerdict::Unknown,
            route_blocked: false,
            reachable: true,
            offline_bypass: false,
            probing: false,
            incident: 0,
            modal_dismissed: false,
            banner_dismissed: false,
            modal_dismissed_at: None,
            cooling: [None, None],
            degraded: Degraded::default(),
            degraded_watched: false,
            timeouts: Window::new(TIMEOUT_WINDOW),
            last_run: None,
            trailing: false,
            alive_gen: 0,
            recheck: None,
            offline_check: false,
            auto_check_at: None,
            remote_cache: None,
        }
    }
}

impl Book {
    pub(crate) fn view(&self, now: Instant, session: Option<&Session>) -> Hosts {
        let main_degraded = self.degraded.active(now);
        let gates = Gates {
            premium: session.is_some_and(|session| session.premium),
            session: session.is_some(),
            main_degraded,
            offline_bypass: self.offline_bypass,
        };
        let offline = self.offline_bypass || !self.reachable || self.net == NetVerdict::NoInternet;
        Hosts {
            main: self.main,
            star: self.star,
            net: self.net,
            remote: self.remote,
            route_blocked: self.route_blocked,
            main_degraded,
            reachable: self.reachable,
            offline_bypass: self.offline_bypass,
            offline,
            probing: self.probing,
            incident: self.incident,
            modal_dismissed: self.modal_dismissed,
            banner_dismissed: self.banner_dismissed,
            failover: failover(self.main, self.star, self.net, gates),
        }
    }

    pub(crate) fn facts(&self, now: Instant, session: Option<&Session>) -> Facts {
        Facts {
            main: self.main,
            star: self.star,
            main_degraded: self.degraded.active(now),
            star_healthy: self.healthy(Host::Star, now),
            premium: session.is_some_and(|session| session.premium),
            session: session.is_some(),
        }
    }

    pub(crate) fn verdict(&self, host: Host) -> HostVerdict {
        match host {
            Host::Main => self.main,
            Host::Star => self.star,
        }
    }

    pub(crate) fn healthy(&self, host: Host, now: Instant) -> bool {
        self.cooling[slot(host)].is_none_or(|until| now >= until)
    }

    pub(crate) fn cool(&mut self, host: Host, now: Instant, wait: Option<Duration>) {
        let wait = wait.map_or(COOLDOWN, |wait| wait.max(COOLDOWN));
        self.cooling[slot(host)] = Some(now + wait);
    }

    pub(crate) fn warm(&mut self, host: Host) {
        self.cooling[slot(host)] = None;
    }

    pub(crate) fn settle_offline(&mut self, reachable: bool) {
        if !std::mem::take(&mut self.offline_check) {
            return;
        }
        if !reachable {
            self.reachable = false;
        }
    }

    pub(crate) fn open_incident(&mut self, now: Instant) {
        self.incident += 1;
        self.banner_dismissed = false;
        self.modal_dismissed = self
            .modal_dismissed_at
            .is_some_and(|at| now.saturating_duration_since(at) < MODAL_RESHOW_SUPPRESS);
    }
}

fn slot(host: Host) -> usize {
    match host {
        Host::Main => 0,
        Host::Star => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_passive_failure_cools_a_host_for_at_least_thirty_seconds() {
        let start = Instant::now();
        let mut book = Book::default();
        assert!(book.healthy(Host::Star, start));
        book.cool(Host::Star, start, None);
        assert!(!book.healthy(Host::Star, start + Duration::from_secs(29)));
        assert!(book.healthy(Host::Star, start + Duration::from_secs(30)));
        book.cool(Host::Star, start, Some(Duration::from_secs(5)));
        assert!(!book.healthy(Host::Star, start + Duration::from_secs(29)));
        book.cool(Host::Star, start, Some(Duration::from_secs(90)));
        assert!(!book.healthy(Host::Star, start + Duration::from_secs(60)));
        book.warm(Host::Star);
        assert!(book.healthy(Host::Star, start));
        assert!(book.healthy(Host::Main, start));
    }

    #[test]
    fn a_recently_dismissed_modal_stays_closed_on_a_new_incident() {
        let start = Instant::now();
        let mut book = Book::default();
        book.open_incident(start);
        assert_eq!(book.incident, 1);
        assert!(!book.modal_dismissed);
        book.modal_dismissed = true;
        book.banner_dismissed = true;
        book.modal_dismissed_at = Some(start);
        book.open_incident(start + Duration::from_secs(60));
        assert!(book.modal_dismissed);
        assert!(!book.banner_dismissed);
        book.open_incident(start + Duration::from_secs(601));
        assert!(!book.modal_dismissed);
    }

    #[test]
    fn the_offline_check_settles_once() {
        let mut book = Book::default();
        book.settle_offline(false);
        assert!(book.reachable);
        book.offline_check = true;
        book.settle_offline(false);
        assert!(!book.reachable);
        assert!(!book.offline_check);
    }
}
