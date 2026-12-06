use std::sync::{Arc, Mutex, PoisonError};

use sc_app::{Opener, Slice, Store as AppStore};
use sc_store::Doc;
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::task::AbortHandle;

use crate::config::Timing;
use crate::lastfm::Lastfm;
use crate::listenbrainz::Listenbrainz;
use crate::status::{ErrorKind, LastError, Live, SERVICES, ScrobbleStatus, Service, ServiceStatus};
use crate::stored::{Profile, Stored};
use crate::tracker::Tracker;

pub(crate) struct Flow {
    pub attempt: u64,
    pub token: Option<String>,
    pub poll: Option<AbortHandle>,
}

pub(crate) struct Inner {
    pub lastfm: Option<Lastfm>,
    pub listenbrainz: Listenbrainz,
    pub runtime: Handle,
    pub opener: Arc<dyn Opener>,
    pub timing: Timing,
    pub doc: Doc<Stored>,
    pub app_store: AppStore,
    pub state: Slice<ScrobbleStatus>,
    pub live: Slice<Live>,
    pub drawing: watch::Receiver<bool>,
    pub flushing: Arc<tokio::sync::Mutex<()>>,
    pub checking: Arc<tokio::sync::Mutex<()>>,
    pub flow: Mutex<Flow>,
    pub tracker: Mutex<Tracker>,
    pub tasks: Mutex<Vec<AbortHandle>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Ok(mut flow) = self.flow.lock()
            && let Some(poll) = flow.poll.take()
        {
            poll.abort();
        }
        if let Ok(tasks) = self.tasks.lock() {
            for handle in tasks.iter() {
                handle.abort();
            }
        }
    }
}

pub(crate) enum Login {
    Lastfm(Lastfm, String),
    Listenbrainz(Listenbrainz, String),
}

pub(crate) struct Parts {
    pub lastfm: Option<Lastfm>,
    pub listenbrainz: Listenbrainz,
    pub runtime: Handle,
    pub opener: Arc<dyn Opener>,
    pub timing: Timing,
    pub doc: Doc<Stored>,
    pub app_store: AppStore,
    pub state: Slice<ScrobbleStatus>,
    pub live: Slice<Live>,
    pub drawing: watch::Receiver<bool>,
}

#[derive(Clone)]
pub struct Scrobbler(pub(crate) Arc<Inner>);

impl Scrobbler {
    pub(crate) fn new(parts: Parts) -> Self {
        let scrobbler = Self(Arc::new(Inner {
            lastfm: parts.lastfm,
            listenbrainz: parts.listenbrainz,
            runtime: parts.runtime,
            opener: parts.opener,
            timing: parts.timing,
            doc: parts.doc,
            app_store: parts.app_store,
            state: parts.state,
            live: parts.live,
            drawing: parts.drawing,
            flushing: Arc::new(tokio::sync::Mutex::new(())),
            checking: Arc::new(tokio::sync::Mutex::new(())),
            flow: Mutex::new(Flow {
                attempt: 0,
                token: None,
                poll: None,
            }),
            tracker: Mutex::new(Tracker::default()),
            tasks: Mutex::new(Vec::new()),
        }));
        scrobbler.publish();
        scrobbler
    }

    pub fn status(&self) -> ScrobbleStatus {
        self.0.state.get()
    }

    pub(crate) fn login(&self, service: Service) -> Option<Login> {
        self.0.doc.read(|stored| match service {
            Service::Lastfm => {
                let account = stored.accounts.lastfm.as_ref()?;
                let client = self.0.lastfm.clone()?;
                Some(Login::Lastfm(client, account.key.clone()))
            }
            Service::Listenbrainz => {
                let account = stored.accounts.listenbrainz.as_ref()?;
                Some(Login::Listenbrainz(
                    self.0.listenbrainz.clone(),
                    account.token.clone(),
                ))
            }
        })
    }

    pub(crate) fn publish(&self) {
        let [lastfm, listenbrainz] = SERVICES.map(|service| ServiceStatus {
            available: service == Service::Listenbrainz || self.0.lastfm.is_some(),
            profile: self
                .0
                .doc
                .read(|stored| stored.accounts.profile(service).cloned()),
            pending: self.0.doc.read(|stored| stored.queue.list(service).len()),
        });
        let mut next = self.0.state.get();
        next.lastfm = lastfm;
        next.listenbrainz = listenbrainz;
        self.0.state.set_if_changed(next);
        let has_account = SERVICES
            .iter()
            .any(|service| self.login(*service).is_some());
        let mut tracker = self
            .0
            .tracker
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        tracker.set_account(has_account);
        self.sync_live(&tracker);
    }

    pub(crate) fn fail(&self, service: Service, kind: ErrorKind, detail: String) {
        tracing::warn!(?service, ?kind, %detail, "scrobble");
        self.0.state.update(|state| {
            state.last_error = Some(LastError {
                service,
                kind,
                detail,
            });
        });
    }

    pub(crate) fn clear_error(&self, service: Service) {
        self.0.state.update(|state| {
            if state
                .last_error
                .as_ref()
                .is_some_and(|error| error.service == service)
            {
                state.last_error = None;
            }
        });
    }

    pub(crate) async fn save(&self) {
        if let Err(error) = self.0.doc.flush().await {
            tracing::warn!(%error, "scrobble data was not saved");
        }
    }

    pub(crate) fn apply_lastfm(&self, key: String, profile: Profile) {
        self.0.doc.update(|stored| {
            stored.accounts.lastfm = Some(crate::stored::LastfmAccount { key, profile });
        });
        self.clear_error(Service::Lastfm);
        self.publish();
    }

    pub(crate) async fn connect_lastfm(&self, key: String, profile: Profile) {
        self.0.doc.update(|stored| {
            stored.accounts.lastfm = Some(crate::stored::LastfmAccount { key, profile });
        });
        self.connected(Service::Lastfm).await;
    }

    pub(crate) async fn connect_listenbrainz(&self, token: String, profile: Profile) {
        self.0.doc.update(|stored| {
            stored.accounts.listenbrainz =
                Some(crate::stored::ListenbrainzAccount { token, profile });
        });
        self.connected(Service::Listenbrainz).await;
    }

    async fn connected(&self, service: Service) {
        self.clear_error(service);
        self.save().await;
        self.publish();
    }

    pub async fn disconnect(&self, service: Service) -> ScrobbleStatus {
        let _flush = self.0.flushing.lock().await;
        self.0.doc.update(|stored| {
            stored.accounts.forget(service);
            stored.queue.list_mut(service).clear();
        });
        self.clear_error(service);
        self.save().await;
        self.publish();
        self.status()
    }

    pub(crate) fn apply_drop_session(&self, service: Service) {
        self.0.doc.update(|stored| stored.accounts.forget(service));
        self.fail(service, ErrorKind::Session, "session expired".into());
        self.publish();
    }

    pub(crate) async fn drop_session(&self, service: Service) {
        self.0.doc.update(|stored| stored.accounts.forget(service));
        self.fail(service, ErrorKind::Session, "session expired".into());
        self.save().await;
        self.publish();
    }

    pub async fn refresh_profiles(&self) -> ScrobbleStatus {
        for service in SERVICES {
            let name = self
                .0
                .doc
                .read(|stored| stored.accounts.profile(service).map(|p| p.name.clone()));
            let (Some(login), Some(name)) = (self.login(service), name) else {
                continue;
            };
            let fetched = match login {
                Login::Lastfm(client, _) => client.profile(&name).await,
                Login::Listenbrainz(client, _) => client.profile(&name).await,
            };
            match fetched {
                Ok(profile) => {
                    self.0
                        .doc
                        .update(|stored| stored.accounts.set_profile(service, profile));
                }
                Err(error) => tracing::warn!(%error, "scrobble profile refresh failed"),
            }
        }
        self.save().await;
        self.publish();
        self.status()
    }
}
