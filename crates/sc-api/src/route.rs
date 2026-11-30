use std::time::Duration;

use crate::call::Method;
use crate::hosts::HostVerdict;

pub const REFRESH_PATH: &str = "/auth/soundcloud/refresh";
pub const SUBSCRIPTION_PATH: &str = "/me/subscription";

const AUTH_BUDGET: Duration = Duration::from_secs(30);
const SUBSCRIPTION_BUDGET: Duration = Duration::from_secs(30);
const DATA_BUDGET: Duration = Duration::from_secs(90);
pub(crate) const DOWN_HOST_BUDGET: Duration = Duration::from_secs(10);
pub(crate) const SLOW_ANSWER: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    Main,
    Star,
}

impl Host {
    pub fn label(self) -> &'static str {
        match self {
            Host::Main => "main",
            Host::Star => "star",
        }
    }

    fn other(self) -> Host {
        match self {
            Host::Main => Host::Star,
            Host::Star => Host::Main,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Facts {
    pub main: HostVerdict,
    pub star: HostVerdict,
    pub main_degraded: bool,
    pub star_healthy: bool,
    pub premium: bool,
    pub session: bool,
}

impl Facts {
    fn main_last_resort(&self) -> bool {
        self.main == HostVerdict::Down || (self.main_degraded && self.premium)
    }

    pub(crate) fn control(&self) -> Host {
        if self.main == HostVerdict::Down {
            return if self.star == HostVerdict::Up {
                Host::Star
            } else {
                Host::Main
            };
        }
        if self.main_degraded && self.premium && self.star != HostVerdict::Down {
            return Host::Star;
        }
        Host::Main
    }

    pub(crate) fn hosts(&self, path: &str) -> Vec<Host> {
        if path == SUBSCRIPTION_PATH {
            return if self.main_last_resort() {
                vec![Host::Star, Host::Main]
            } else {
                vec![Host::Main, Host::Star]
            };
        }
        if path.starts_with("/auth/login") || path.starts_with("/rooms") {
            return vec![Host::Main];
        }
        if path.starts_with(REFRESH_PATH) {
            let primary = self.control();
            return vec![primary, primary.other()];
        }
        if path.starts_with("/auth/") {
            return vec![self.control()];
        }
        if !self.premium || !self.session {
            return vec![Host::Main];
        }
        if self.star_healthy || self.main_last_resort() {
            vec![Host::Star, Host::Main]
        } else {
            vec![Host::Main, Host::Star]
        }
    }
}

pub(crate) fn budget(path: &str) -> Duration {
    if path.starts_with("/auth/") {
        AUTH_BUDGET
    } else if path == SUBSCRIPTION_PATH {
        SUBSCRIPTION_BUDGET
    } else {
        DATA_BUDGET
    }
}

pub(crate) fn bad_main_sample(path: &str, answered: bool, took: Duration, long_poll: bool) -> bool {
    if !answered {
        return true;
    }
    if long_poll || path.starts_with("/auth/") {
        return false;
    }
    took >= SLOW_ANSWER
}

pub(crate) fn fails_over(status: u16) -> bool {
    status >= 500 || status == 401 || status == 403
}

pub(crate) fn infrastructure(status: u16, body: &str) -> bool {
    if status < 500 {
        return false;
    }
    let body = body.to_lowercase();
    body.contains("<html") || body.contains("no server is available")
}

pub(crate) fn replayable(path: &str, method: &Method, status: u16, body: &str) -> bool {
    if *method == Method::GET || *method == Method::HEAD {
        return true;
    }
    if infrastructure(status, body) {
        return true;
    }
    path.starts_with(REFRESH_PATH) && status == 401
}

#[cfg(test)]
mod tests {
    use super::*;
    use Host::{Main, Star};

    fn facts() -> Facts {
        Facts {
            main: HostVerdict::Up,
            star: HostVerdict::Up,
            main_degraded: false,
            star_healthy: true,
            premium: true,
            session: true,
        }
    }

    #[test]
    fn free_users_and_guests_stay_on_main() {
        let free = Facts {
            premium: false,
            ..facts()
        };
        assert_eq!(free.hosts("/tracks"), [Main]);
        let guest = Facts {
            session: false,
            ..facts()
        };
        assert_eq!(guest.hosts("/tracks"), [Main]);
    }

    #[test]
    fn premium_goes_to_star_first_and_keeps_main_as_backup() {
        assert_eq!(facts().hosts("/tracks"), [Star, Main]);
    }

    #[test]
    fn a_cooling_star_sends_premium_to_main_while_main_can_answer() {
        let cooling = Facts {
            star_healthy: false,
            ..facts()
        };
        assert_eq!(cooling.hosts("/tracks"), [Main, Star]);
        let main_down = Facts {
            main: HostVerdict::Down,
            ..cooling
        };
        assert_eq!(main_down.hosts("/tracks"), [Star, Main]);
        let main_degraded = Facts {
            main_degraded: true,
            ..cooling
        };
        assert_eq!(main_degraded.hosts("/tracks"), [Star, Main]);
    }

    #[test]
    fn subscription_asks_both_with_main_first_unless_main_is_last_resort() {
        let free = Facts {
            premium: false,
            ..facts()
        };
        assert_eq!(free.hosts(SUBSCRIPTION_PATH), [Main, Star]);
        let down = Facts {
            main: HostVerdict::Down,
            ..free
        };
        assert_eq!(down.hosts(SUBSCRIPTION_PATH), [Star, Main]);
        let degraded_free = Facts {
            main_degraded: true,
            ..free
        };
        assert_eq!(degraded_free.hosts(SUBSCRIPTION_PATH), [Main, Star]);
        let degraded_premium = Facts {
            main_degraded: true,
            ..facts()
        };
        assert_eq!(degraded_premium.hosts(SUBSCRIPTION_PATH), [Star, Main]);
    }

    #[test]
    fn login_and_rooms_are_pinned_to_main() {
        let down = Facts {
            main: HostVerdict::Down,
            ..facts()
        };
        assert_eq!(down.hosts("/auth/login"), [Main]);
        assert_eq!(down.hosts("/auth/login/status"), [Main]);
        assert_eq!(down.hosts("/rooms/abc"), [Main]);
    }

    #[test]
    fn control_plane_uses_one_host_by_verdict() {
        assert_eq!(facts().hosts("/auth/logout"), [Main]);
        let down = Facts {
            main: HostVerdict::Down,
            ..facts()
        };
        assert_eq!(down.hosts("/auth/logout"), [Star]);
        let all_down = Facts {
            star: HostVerdict::Down,
            ..down
        };
        assert_eq!(all_down.hosts("/auth/logout"), [Main]);
        let degraded = Facts {
            main_degraded: true,
            ..facts()
        };
        assert_eq!(degraded.hosts("/auth/session"), [Star]);
        let degraded_free = Facts {
            premium: false,
            ..degraded
        };
        assert_eq!(degraded_free.hosts("/auth/session"), [Main]);
        let degraded_star_down = Facts {
            star: HostVerdict::Down,
            ..degraded
        };
        assert_eq!(degraded_star_down.hosts("/auth/session"), [Main]);
    }

    #[test]
    fn refresh_asks_the_control_host_then_the_other() {
        assert_eq!(facts().hosts(REFRESH_PATH), [Main, Star]);
        let down = Facts {
            main: HostVerdict::Down,
            ..facts()
        };
        assert_eq!(down.hosts(REFRESH_PATH), [Star, Main]);
    }

    #[test]
    fn budgets_follow_the_plane() {
        assert_eq!(budget("/auth/session"), Duration::from_secs(30));
        assert_eq!(budget(SUBSCRIPTION_PATH), Duration::from_secs(30));
        assert_eq!(budget("/recommendations"), Duration::from_secs(90));
    }

    #[test]
    fn slow_answers_count_against_main_except_auth_and_long_polls() {
        let slow = Duration::from_secs(13);
        let quick = Duration::from_secs(1);
        assert!(bad_main_sample("/tracks", false, quick, false));
        assert!(bad_main_sample("/tracks", true, slow, false));
        assert!(!bad_main_sample("/tracks", true, quick, false));
        assert!(!bad_main_sample("/auth/session", true, slow, false));
        assert!(!bad_main_sample("/rooms/a", true, slow, true));
        assert!(bad_main_sample("/auth/session", false, quick, false));
    }

    #[test]
    fn only_host_failures_fail_over() {
        for status in [500, 502, 503, 401, 403] {
            assert!(fails_over(status), "{status}");
        }
        for status in [400, 404, 409, 429] {
            assert!(!fails_over(status), "{status}");
        }
    }

    #[test]
    fn reads_replay_and_writes_replay_only_on_an_infrastructure_page() {
        assert!(replayable("/tracks", &Method::GET, 500, "{}"));
        assert!(replayable("/tracks", &Method::HEAD, 401, ""));
        assert!(!replayable("/likes", &Method::POST, 500, r#"{"code":"x"}"#));
        assert!(replayable(
            "/likes",
            &Method::POST,
            502,
            "<HTML><body>bad gateway</body>"
        ));
        assert!(replayable(
            "/likes",
            &Method::PUT,
            503,
            "No server is available to handle this request."
        ));
        assert!(!replayable("/likes", &Method::POST, 403, "<html>"));
    }

    #[test]
    fn refresh_replays_only_a_401() {
        assert!(replayable(REFRESH_PATH, &Method::POST, 401, ""));
        assert!(!replayable(REFRESH_PATH, &Method::POST, 409, ""));
        assert!(!replayable(REFRESH_PATH, &Method::POST, 500, "{}"));
        assert!(!replayable("/auth/logout", &Method::POST, 401, ""));
    }
}
