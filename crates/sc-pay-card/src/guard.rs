use std::cell::Cell;

use url::{Host, Url};

use crate::fetch::Request;

const METHODS: [&str; 5] = ["GET", "POST", "PUT", "PATCH", "DELETE"];
const LOCAL_SUFFIXES: [&str; 9] = [
    ".localhost",
    ".local",
    ".internal",
    ".lan",
    ".home",
    ".corp",
    ".intranet",
    ".private",
    ".arpa",
];
const MAX_BODY: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Denied {
    #[error("not_https")]
    NotHttps,
    #[error("bad_url")]
    BadUrl,
    #[error("ip_literal")]
    IpLiteral,
    #[error("foreign_host")]
    ForeignHost,
    #[error("bad_method")]
    BadMethod,
    #[error("bad_header")]
    BadHeader,
    #[error("body_too_big")]
    BodyTooBig,
    #[error("too_many_calls")]
    TooManyCalls,
}

impl Denied {
    pub fn code(&self) -> &'static str {
        match self {
            Denied::NotHttps => "not_https",
            Denied::BadUrl => "bad_url",
            Denied::IpLiteral => "ip_literal",
            Denied::ForeignHost => "foreign_host",
            Denied::BadMethod => "bad_method",
            Denied::BadHeader => "bad_header",
            Denied::BodyTooBig => "body_too_big",
            Denied::TooManyCalls => "too_many_calls",
        }
    }
}

pub struct Guard {
    hosts: Vec<String>,
    max_calls: u32,
    calls: Cell<u32>,
}

impl Guard {
    pub fn new(hosts: &[String], max_calls: u32) -> Self {
        Self {
            hosts: hosts.iter().map(|host| host.to_ascii_lowercase()).collect(),
            max_calls,
            calls: Cell::new(0),
        }
    }

    pub fn check(&self, request: &Request) -> Result<(), Denied> {
        let calls = self.calls.get() + 1;
        self.calls.set(calls);
        if calls > self.max_calls {
            return Err(Denied::TooManyCalls);
        }
        self.check_url(&request.url)?;
        if !METHODS.contains(&request.method.to_ascii_uppercase().as_str()) {
            return Err(Denied::BadMethod);
        }
        if request
            .headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("host"))
        {
            return Err(Denied::BadHeader);
        }
        if request.body.len() > MAX_BODY {
            return Err(Denied::BodyTooBig);
        }
        Ok(())
    }

    fn check_url(&self, raw: &str) -> Result<(), Denied> {
        let url = Url::parse(raw).map_err(|_| Denied::BadUrl)?;
        if url.scheme() != "https" {
            return Err(Denied::NotHttps);
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(Denied::BadUrl);
        }
        if url.port().is_some() {
            return Err(Denied::BadUrl);
        }
        match url.host() {
            Some(Host::Domain(name)) if self.hosts.iter().any(|host| host == name) => Ok(()),
            Some(Host::Domain(_)) => Err(Denied::ForeignHost),
            Some(_) => Err(Denied::IpLiteral),
            None => Err(Denied::BadUrl),
        }
    }
}

pub fn valid_host_list(hosts: &[String]) -> bool {
    hosts.iter().all(|host| valid_host(host))
}

fn valid_host(host: &str) -> bool {
    let Ok(url) = Url::parse(&format!("https://{host}/")) else {
        return false;
    };
    let Some(Host::Domain(name)) = url.host() else {
        return false;
    };
    name == host.to_ascii_lowercase()
        && name.contains('.')
        && !name.ends_with('.')
        && !LOCAL_SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
}

pub fn acceptable_page(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(url.host(), Some(Host::Domain(name)) if valid_host(name))
}

pub fn page_on(raw: &str, page_hosts: &[String]) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    let Some(Host::Domain(name)) = url.host() else {
        return false;
    };
    acceptable_page(raw)
        && url.port().is_none()
        && (page_hosts.is_empty()
            || page_hosts.iter().any(|host| {
                let host = host.to_ascii_lowercase();
                name == host || name.ends_with(&format!(".{host}"))
            }))
}

pub fn qr_on(raw: &str, qr_hosts: &[String]) -> bool {
    !qr_hosts.is_empty() && page_on(raw, qr_hosts)
}

#[cfg(test)]
#[path = "guard_tests.rs"]
mod tests;
