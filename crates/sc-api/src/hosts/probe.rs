use std::sync::Arc;
use std::time::Duration;

use tokio::time::{Instant, MissedTickBehavior};

use super::edge_probe::Outcome;
use super::{HostVerdict, NetVerdict};
use crate::api::Api;
use crate::event::ApiEvent;
use crate::route::Host;

const HOP_TIMEOUT: Duration = Duration::from_secs(5);
const CONFIRM_DELAY: Duration = Duration::from_secs(2);
const MIN_GAP: Duration = Duration::from_secs(5);
const RECHECK: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug)]
struct Probe {
    alive: bool,
    net_fail: bool,
}

impl Api {
    pub fn request_probe(&self, force: bool) {
        let now = Instant::now();
        let trailing = {
            let mut book = self.book();
            if book.probing {
                return;
            }
            match book.last_run.map(|at| now.saturating_duration_since(at)) {
                Some(since) if since < MIN_GAP && !force => {
                    if std::mem::replace(&mut book.trailing, true) {
                        return;
                    }
                    Some(MIN_GAP - since)
                }
                _ => {
                    book.probing = true;
                    book.last_run = Some(now);
                    None
                }
            }
        };
        if let Some(wait) = trailing {
            let weak = Arc::downgrade(&self.0);
            self.0.runtime.spawn(async move {
                tokio::time::sleep(wait).await;
                if let Some(shared) = weak.upgrade() {
                    let api = Api(shared);
                    api.book().trailing = false;
                    api.request_probe(false);
                }
            });
            return;
        }
        self.publish();
        let api = self.clone();
        self.0.runtime.spawn(async move {
            api.run().await;
            {
                let mut book = api.book();
                book.last_run = Some(Instant::now());
                book.probing = false;
            }
            api.publish();
        });
    }

    async fn run(&self) {
        let first = self.probe_once(Host::Main).await;
        if first.alive {
            return self.main_up();
        }
        let generation = self.book().alive_gen;
        let (main, (star, early_internet, remote)) =
            tokio::join!(self.confirmed(Host::Main, first), self.star_side(first));
        if main.alive {
            return self.main_up();
        }
        let unreachable = main.net_fail && star.net_fail;
        let internet = match (unreachable, early_internet) {
            (false, _) => NetVerdict::Online,
            (true, Some(internet)) => internet,
            (true, None) => self.check_internet().await,
        };
        if internet == NetVerdict::NoInternet {
            return self.no_internet();
        }
        self.main_down(generation, main, star, remote);
    }

    async fn star_side(&self, main: Probe) -> (Probe, Option<NetVerdict>, HostVerdict) {
        let first = self.probe_once(Host::Star).await;
        let internet = async {
            if main.net_fail && first.net_fail {
                Some(self.check_internet().await)
            } else {
                None
            }
        };
        let remote = async {
            if first.alive {
                HostVerdict::Unknown
            } else {
                self.remote().await
            }
        };
        tokio::join!(self.confirmed(Host::Star, first), internet, remote)
    }

    async fn probe_once(&self, host: Host) -> Probe {
        let url = format!("{}/health", self.base(host));
        match self.edge_probe(&url, HOP_TIMEOUT).await {
            Outcome::Answered(status) => Probe {
                alive: status < 500,
                net_fail: false,
            },
            Outcome::Transport => Probe {
                alive: false,
                net_fail: false,
            },
            Outcome::Unreachable => Probe {
                alive: false,
                net_fail: true,
            },
        }
    }

    async fn confirmed(&self, host: Host, first: Probe) -> Probe {
        if first.alive {
            return first;
        }
        tokio::time::sleep(CONFIRM_DELAY).await;
        let second = self.probe_once(host).await;
        if second.alive {
            return second;
        }
        Probe {
            alive: false,
            net_fail: first.net_fail && second.net_fail,
        }
    }

    fn main_up(&self) {
        {
            let mut book = self.book();
            book.settle_offline(true);
            book.star = HostVerdict::Unknown;
            book.net = NetVerdict::Online;
            book.reachable = true;
        }
        self.mark_healthy(Host::Main);
        self.publish();
    }

    fn no_internet(&self) {
        {
            let mut book = self.book();
            book.settle_offline(false);
            book.main = HostVerdict::Unknown;
            book.star = HostVerdict::Unknown;
            book.net = NetVerdict::NoInternet;
        }
        tracing::warn!("[Host] no internet");
        self.publish();
        self.start_recheck();
    }

    fn main_down(&self, generation: u64, main: Probe, star: Probe, remote: HostVerdict) {
        let premium = self.session().is_some_and(|session| session.premium);
        let opened = {
            let mut book = self.book();
            if book.alive_gen != generation {
                book.settle_offline(true);
                return;
            }
            book.settle_offline(!(main.net_fail && (!premium || star.net_fail)));
            let opened = book.main != HostVerdict::Down;
            if opened {
                book.open_incident(Instant::now());
            }
            book.main = HostVerdict::Down;
            book.star = if star.alive {
                HostVerdict::Up
            } else {
                HostVerdict::Down
            };
            book.net = NetVerdict::Online;
            book.route_blocked = main.net_fail && star.net_fail;
            book.remote = if star.alive {
                HostVerdict::Unknown
            } else {
                remote
            };
            opened
        };
        self.publish();
        if opened {
            tracing::warn!("[Host] main is down, star alive: {}", star.alive);
            self.0.net.request_auto_check("main-down");
        }
        if star.alive {
            self.mark_healthy(Host::Star);
        }
        self.emit(ApiEvent::PremiumSuspect);
        self.start_recheck();
    }

    fn start_recheck(&self) {
        let mut book = self.book();
        if book.recheck.is_some() {
            return;
        }
        let weak = Arc::downgrade(&self.0);
        let task = self.0.runtime.spawn(async move {
            let mut ticks = tokio::time::interval_at(Instant::now() + RECHECK, RECHECK);
            ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                ticks.tick().await;
                let Some(shared) = weak.upgrade() else {
                    return;
                };
                Api(shared).request_probe(false);
            }
        });
        book.recheck = Some(task.abort_handle());
    }
}
