use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use sc_net::{FetchRequest, Net};
use sc_store::Doc;
use tokio::runtime::Handle;
use tokio::sync::{broadcast, watch};
use tokio::time::Instant;

use crate::event::ApiEvent;
use crate::hosts::Hosts;
use crate::hosts::book::Book;
use crate::route::Host;
use crate::status::AppStatus;
use crate::trouble::Trouble;

const EVENT_CAPACITY: usize = 256;
const FIRST_ID: u32 = 0x8000_0000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub token: String,
    pub premium: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beacon {
    pub url: String,
    pub status: u16,
    pub body_starts: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoints {
    pub main: String,
    pub star: String,
    pub status: String,
    pub beacons: Vec<Beacon>,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            main: "https://api.scnative.dev".to_string(),
            star: "https://api-star.scnative.dev".to_string(),
            status: "https://status.getsoundcloud.app/api/verdict".to_string(),
            beacons: vec![
                beacon("https://www.gstatic.com/generate_204", 204, ""),
                beacon(
                    "https://detectportal.firefox.com/success.txt",
                    200,
                    "success",
                ),
                beacon("https://www.cloudflare.com/cdn-cgi/trace", 200, ""),
            ],
        }
    }
}

fn beacon(url: &str, status: u16, body_starts: &str) -> Beacon {
    Beacon {
        url: url.to_string(),
        status,
        body_starts: body_starts.to_string(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProbeTiming {
    pub hop_timeout: Duration,
    pub confirm_delay: Duration,
    pub internet_timeout: Duration,
    pub remote_timeout: Duration,
}

impl Default for ProbeTiming {
    fn default() -> Self {
        Self {
            hop_timeout: Duration::from_secs(5),
            confirm_delay: Duration::from_secs(2),
            internet_timeout: Duration::from_secs(10),
            remote_timeout: Duration::from_secs(10),
        }
    }
}

pub(crate) struct Shared {
    pub(crate) net: Net,
    pub(crate) endpoints: Endpoints,
    pub(crate) probe_timing: ProbeTiming,
    pub(crate) runtime: Handle,
    session: Mutex<Option<Session>>,
    book: Mutex<Book>,
    status: Mutex<Option<Doc<AppStatus>>>,
    trouble: Mutex<Trouble>,
    view: watch::Sender<Hosts>,
    events: broadcast::Sender<ApiEvent>,
    next_id: AtomicU32,
}

#[derive(Clone)]
pub struct Api(pub(crate) Arc<Shared>);

impl Api {
    pub fn new(net: Net, endpoints: Endpoints) -> Self {
        Self::with_probe_timing(net, endpoints, ProbeTiming::default())
    }

    pub fn with_probe_timing(net: Net, endpoints: Endpoints, probe_timing: ProbeTiming) -> Self {
        let book = Book::default();
        let view = watch::Sender::new(book.view(Instant::now(), None));
        let (events, _) = broadcast::channel(EVENT_CAPACITY);
        Self(Arc::new(Shared {
            net,
            endpoints,
            probe_timing,
            runtime: Handle::current(),
            session: Mutex::new(None),
            book: Mutex::new(book),
            status: Mutex::new(None),
            trouble: Mutex::new(Trouble::default()),
            view,
            events,
            next_id: AtomicU32::new(FIRST_ID),
        }))
    }

    pub fn set_session(&self, session: Option<Session>) {
        let signed_in = session.is_some();
        if !signed_in {
            *self.trouble() = Trouble::default();
        }
        *lock(&self.0.session) = session;
        if signed_in && self.offline_bypass() {
            self.write_offline_bypass(false);
        }
        self.publish();
    }

    pub(crate) fn attach_status(&self, doc: Doc<AppStatus>) {
        let mut bypass = doc.read(|status| status.offline_bypass);
        if bypass && self.session().is_some() {
            bypass = false;
            doc.set(AppStatus {
                offline_bypass: false,
            });
        }
        *lock(&self.0.status) = Some(doc);
        self.book().offline_bypass = bypass;
        self.publish();
    }

    pub fn offline_bypass(&self) -> bool {
        self.book().offline_bypass
    }

    pub fn set_offline_bypass(&self, enabled: bool) {
        self.write_offline_bypass(enabled);
        self.publish();
    }

    fn write_offline_bypass(&self, enabled: bool) {
        self.book().offline_bypass = enabled;
        if let Some(doc) = lock(&self.0.status).as_ref() {
            doc.set(AppStatus {
                offline_bypass: enabled,
            });
        }
    }

    pub fn session(&self) -> Option<Session> {
        lock(&self.0.session).clone()
    }

    pub fn net(&self) -> &Net {
        &self.0.net
    }

    pub fn base_for(&self, path: &str) -> String {
        let session = self.session();
        let hosts = self
            .book()
            .facts(Instant::now(), session.as_ref())
            .hosts(path);
        let host = hosts.first().copied().unwrap_or(Host::Main);
        self.base(host).to_string()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ApiEvent> {
        self.0.events.subscribe()
    }

    pub fn hosts(&self) -> watch::Receiver<Hosts> {
        self.0.view.subscribe()
    }

    pub(crate) fn book(&self) -> MutexGuard<'_, Book> {
        lock(&self.0.book)
    }

    pub(crate) fn trouble(&self) -> MutexGuard<'_, Trouble> {
        lock(&self.0.trouble)
    }

    pub(crate) fn emit(&self, event: ApiEvent) {
        let _ = self.0.events.send(event);
    }

    pub(crate) fn publish(&self) {
        let session = self.session();
        let book = self.book();
        let hosts = book.view(Instant::now(), session.as_ref());
        self.0.view.send_if_modified(|current| {
            let changed = *current != hosts;
            *current = hosts;
            changed
        });
        drop(book);
    }

    pub(crate) fn next_id(&self) -> u32 {
        self.0.next_id.fetch_add(1, Ordering::Relaxed) | FIRST_ID
    }

    pub(crate) fn base(&self, host: Host) -> &str {
        match host {
            Host::Main => &self.0.endpoints.main,
            Host::Star => &self.0.endpoints.star,
        }
    }

    pub(crate) fn get(&self, url: &str, timeout: Duration) -> FetchRequest {
        FetchRequest {
            id: self.next_id(),
            url: url.to_string(),
            method: "GET".to_string(),
            headers: Vec::new(),
            body: None,
            timeout_ms: Some(timeout.as_millis() as u64),
            route: None,
            long_poll: false,
            trace: None,
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
