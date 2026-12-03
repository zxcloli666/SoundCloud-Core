use std::sync::{Arc, PoisonError, Weak};

use crate::error::ApiError;
use crate::lastfm;
use crate::listenbrainz::{self, ListenType};
use crate::scrobbler::{Inner, Login, Scrobbler};
use crate::status::{ErrorKind, SERVICES, ScrobbleStatus, Service};
use crate::stored::{Profile, Scrobble};

impl Scrobbler {
    pub(crate) async fn enqueue_weak(weak: Weak<Inner>, track: Scrobble) {
        let Some(track) = track.cleaned() else { return };
        let Some(inner) = weak.upgrade() else { return };
        let scrobbler = Scrobbler(inner);
        let mut queued = false;
        for service in SERVICES {
            if scrobbler.login(service).is_some() {
                scrobbler
                    .0
                    .doc
                    .update(|stored| stored.queue.push(service, track.clone()));
                queued = true;
            }
        }
        if !queued {
            return;
        }
        scrobbler.publish();
        drop(scrobbler);
        Self::flush_all_weak(&weak).await;
    }

    pub(crate) async fn now_playing_weak(weak: Weak<Inner>, track: Scrobble) {
        let Some(track) = track.cleaned() else { return };
        for service in SERVICES {
            let login = {
                let Some(inner) = weak.upgrade() else { return };
                Scrobbler(inner).login(service)
            };
            let result = match login {
                Some(Login::Lastfm(client, key)) => client.now_playing(&key, &track).await,
                Some(Login::Listenbrainz(client, token)) => {
                    let batch = std::slice::from_ref(&track);
                    client.submit(&token, batch, ListenType::PlayingNow).await
                }
                None => continue,
            };
            match result {
                Ok(()) => {}
                Err(ApiError::Session) => {
                    if let Some(inner) = weak.upgrade() {
                        Scrobbler(inner).apply_drop_session(service);
                    }
                }
                Err(error) => tracing::warn!(%error, "scrobble now playing failed"),
            }
        }
    }

    async fn flush_all_weak(weak: &Weak<Inner>) {
        let flushing = {
            let Some(inner) = weak.upgrade() else { return };
            inner.flushing.clone()
        };
        let _flush = flushing.lock().await;
        for service in SERVICES {
            Self::flush_weak(weak, service).await;
        }
    }

    async fn flush_weak(weak: &Weak<Inner>, service: Service) {
        let size = match service {
            Service::Lastfm => lastfm::BATCH,
            Service::Listenbrainz => listenbrainz::BATCH,
        };
        let mut changed = false;
        loop {
            let (batch, login) = {
                let Some(inner) = weak.upgrade() else { return };
                let scrobbler = Scrobbler(inner);
                let batch: Vec<Scrobble> = scrobbler.0.doc.read(|stored| {
                    stored
                        .queue
                        .list(service)
                        .iter()
                        .take(size)
                        .cloned()
                        .collect()
                });
                (batch, scrobbler.login(service))
            };
            let Some(login) = login else {
                break;
            };
            if batch.is_empty() {
                break;
            }
            let sent = match &login {
                Login::Lastfm(client, key) => client.scrobble(key, &batch).await,
                Login::Listenbrainz(client, token) => {
                    let kind = ListenType::for_batch(batch.len());
                    client.submit(token, &batch, kind).await
                }
            };
            let Some(inner) = weak.upgrade() else { return };
            let scrobbler = Scrobbler(inner);
            match sent {
                Ok(()) => scrobbler.clear_error(service),
                Err(ApiError::Rejected(detail)) => {
                    scrobbler.fail(service, ErrorKind::Rejected, detail);
                }
                Err(ApiError::Session) => {
                    scrobbler.apply_drop_session(service);
                    break;
                }
                Err(error) => {
                    scrobbler.fail(service, ErrorKind::Retry, error.to_string());
                    break;
                }
            }
            scrobbler.0.doc.update(|stored| {
                let list = stored.queue.list_mut(service);
                let sent = batch.len().min(list.len());
                list.drain(..sent);
            });
            changed = true;
        }
        if changed && let Some(inner) = weak.upgrade() {
            Scrobbler(inner).publish();
        }
    }

    pub async fn enqueue(&self, track: Scrobble) {
        let Some(track) = track.cleaned() else { return };
        let mut queued = false;
        for service in SERVICES {
            if self.login(service).is_some() {
                self.0
                    .doc
                    .update(|stored| stored.queue.push(service, track.clone()));
                queued = true;
            }
        }
        if !queued {
            return;
        }
        self.save().await;
        self.publish();
        self.flush_all().await;
    }

    pub async fn now_playing(&self, track: Scrobble) {
        let Some(track) = track.cleaned() else { return };
        for service in SERVICES {
            let result = match self.login(service) {
                Some(Login::Lastfm(client, key)) => client.now_playing(&key, &track).await,
                Some(Login::Listenbrainz(client, token)) => {
                    let batch = std::slice::from_ref(&track);
                    client.submit(&token, batch, ListenType::PlayingNow).await
                }
                None => continue,
            };
            match result {
                Ok(()) => {}
                Err(ApiError::Session) => self.drop_session(service).await,
                Err(error) => tracing::warn!(%error, "scrobble now playing failed"),
            }
        }
    }

    pub async fn flush_all(&self) {
        let _flush = self.0.flushing.lock().await;
        for service in SERVICES {
            self.flush(service).await;
        }
    }

    async fn flush(&self, service: Service) {
        let size = match service {
            Service::Lastfm => lastfm::BATCH,
            Service::Listenbrainz => listenbrainz::BATCH,
        };
        let mut changed = false;
        loop {
            let batch: Vec<Scrobble> = self.0.doc.read(|stored| {
                stored
                    .queue
                    .list(service)
                    .iter()
                    .take(size)
                    .cloned()
                    .collect()
            });
            let Some(login) = self.login(service) else {
                break;
            };
            if batch.is_empty() {
                break;
            }
            match self.send(&login, &batch).await {
                Ok(()) => self.clear_error(service),
                Err(ApiError::Rejected(detail)) => {
                    self.fail(service, ErrorKind::Rejected, detail);
                }
                Err(ApiError::Session) => {
                    self.drop_session(service).await;
                    break;
                }
                Err(error) => {
                    self.fail(service, ErrorKind::Retry, error.to_string());
                    break;
                }
            }
            self.0.doc.update(|stored| {
                let list = stored.queue.list_mut(service);
                let sent = batch.len().min(list.len());
                list.drain(..sent);
            });
            self.save().await;
            changed = true;
        }
        if changed {
            self.publish();
        }
    }

    async fn send(&self, login: &Login, batch: &[Scrobble]) -> Result<(), ApiError> {
        match login {
            Login::Lastfm(client, key) => client.scrobble(key, batch).await,
            Login::Listenbrainz(client, token) => {
                let kind = ListenType::for_batch(batch.len());
                client.submit(token, batch, kind).await
            }
        }
    }

    pub async fn connect_listenbrainz_token(&self, token: &str) -> Result<ScrobbleStatus, String> {
        let token = token.trim().to_owned();
        if token.is_empty() {
            return Err("invalid".into());
        }
        let client = self.0.listenbrainz.clone();
        let name = match client.validate(&token).await {
            Ok(name) => name,
            Err(ApiError::Session | ApiError::Rejected(_)) => return Err("invalid".into()),
            Err(error) => return Err(error.to_string()),
        };
        let profile = client.profile(&name).await.unwrap_or(Profile {
            name,
            ..Profile::default()
        });
        self.connect_listenbrainz(token, profile).await;
        Ok(self.status())
    }

    pub(crate) fn start_flush_loop(&self) {
        let weak: Weak<Inner> = Arc::downgrade(&self.0);
        let timing = self.0.timing;
        let handle = self
            .0
            .runtime
            .spawn(async move {
                tokio::time::sleep(timing.first_flush).await;
                loop {
                    if weak.strong_count() == 0 {
                        return;
                    }
                    Self::flush_all_weak(&weak).await;
                    tokio::time::sleep(timing.flush_every).await;
                }
            })
            .abort_handle();
        self.0
            .tasks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(handle);
    }
}
