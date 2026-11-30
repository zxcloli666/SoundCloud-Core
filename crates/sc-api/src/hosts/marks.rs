use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use super::{HostVerdict, NetVerdict};
use crate::api::Api;
use crate::event::ApiEvent;
use crate::route::Host;

const TIMEOUT_BURST: usize = 3;
const AUTO_CHECK_GAP: Duration = Duration::from_secs(60);

impl Api {
    pub(crate) fn mark_healthy(&self, host: Host) {
        self.book().warm(host);
        match host {
            Host::Main => self.note_main_alive(),
            Host::Star => {
                self.book().star = HostVerdict::Up;
                self.publish();
            }
        }
    }

    pub(crate) fn mark_unhealthy(&self, host: Host, wait: Option<Duration>) {
        self.book().cool(host, Instant::now(), wait);
        if host == Host::Main && wait.is_none() {
            self.request_probe(false);
        }
    }

    pub(crate) fn note_main_alive(&self) {
        let back = {
            let mut book = self.book();
            book.alive_gen += 1;
            if book.main == HostVerdict::Up {
                return;
            }
            let back = book.main == HostVerdict::Down;
            book.main = HostVerdict::Up;
            book.net = NetVerdict::Online;
            book.remote = HostVerdict::Unknown;
            book.reachable = true;
            if let Some(recheck) = book.recheck.take() {
                recheck.abort();
            }
            back
        };
        self.publish();
        if back {
            tracing::info!("[Host] main is back");
            self.emit(ApiEvent::MainBack);
        }
    }

    pub(crate) fn confirm_online(&self) {
        let was = std::mem::replace(&mut self.book().reachable, true);
        if !was {
            self.publish();
        }
    }

    pub(crate) fn note_main_bad(&self) {
        let degraded = self.book().degraded.note_bad(Instant::now());
        if degraded.is_some() {
            self.watch_degraded();
        }
    }

    pub(crate) fn mark_main_degraded(&self) {
        self.book().degraded.mark(Instant::now());
        self.watch_degraded();
    }

    fn watch_degraded(&self) {
        let watched = std::mem::replace(&mut self.book().degraded_watched, true);
        self.publish();
        if watched {
            return;
        }
        tracing::info!("[Host] main is degraded, premium goes to star");
        let weak = Arc::downgrade(&self.0);
        self.0.runtime.spawn(async move {
            loop {
                let Some(shared) = weak.upgrade() else {
                    return;
                };
                let api = Api(shared);
                let until = {
                    let mut book = api.book();
                    let until = book
                        .degraded
                        .until()
                        .filter(|until| Instant::now() < *until);
                    book.degraded_watched = until.is_some();
                    until
                };
                let Some(until) = until else {
                    api.publish();
                    return;
                };
                drop(api);
                tokio::time::sleep_until(until).await;
            }
        });
    }

    pub(crate) fn note_request_timeout(&self) {
        if self.book().timeouts.hit(Instant::now()) >= TIMEOUT_BURST {
            self.request_probe(false);
        }
    }

    pub(crate) fn note_unreachable(&self) {
        let now = Instant::now();
        let check = {
            let mut book = self.book();
            book.offline_check = true;
            let due = book
                .auto_check_at
                .is_none_or(|at| now.saturating_duration_since(at) >= AUTO_CHECK_GAP);
            if due {
                book.auto_check_at = Some(now);
            }
            if book.net == NetVerdict::NoInternet
                || (book.main == HostVerdict::Down && book.route_blocked)
            {
                book.settle_offline(false);
            }
            due
        };
        self.publish();
        if check {
            self.0.net.request_auto_check("unreachable");
        }
        self.request_probe(false);
    }

    pub(crate) fn dismiss_modal(&self) {
        {
            let mut book = self.book();
            book.modal_dismissed = true;
            book.modal_dismissed_at = Some(Instant::now());
        }
        self.publish();
    }

    pub(crate) fn dismiss_banner(&self) {
        self.book().banner_dismissed = true;
        self.publish();
    }

    pub(crate) fn reopen_modal(&self) {
        self.book().modal_dismissed = false;
        self.publish();
    }
}
