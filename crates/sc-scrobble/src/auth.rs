use std::sync::{Arc, PoisonError, Weak};
use std::time::Instant;

use sc_rpc::RpcError;

use crate::error::ApiError;
use crate::scrobbler::{Inner, Scrobbler};
use crate::status::{AuthFailure, AuthPhase};
use crate::stored::Profile;

fn unavailable() -> RpcError {
    RpcError::new("unavailable", "Last.fm keys are not built in")
}

fn expired() -> RpcError {
    RpcError::new("expired", "the Last.fm token is gone")
}

impl Scrobbler {
    fn phase(&self) -> AuthPhase {
        self.0.state.read(|state| state.lastfm_auth.clone())
    }

    fn set_phase(&self, phase: AuthPhase) {
        self.0.state.update(|state| state.lastfm_auth = phase);
    }

    fn reset_flow(&self) -> u64 {
        let mut flow = self.0.flow.lock().unwrap_or_else(PoisonError::into_inner);
        flow.attempt += 1;
        flow.token = None;
        if let Some(poll) = flow.poll.take() {
            poll.abort();
        }
        flow.attempt
    }

    fn is_current(&self, attempt: u64) -> bool {
        let flow = self.0.flow.lock().unwrap_or_else(PoisonError::into_inner);
        flow.attempt == attempt
    }

    fn keep_token(&self, attempt: u64, token: &str) -> bool {
        let mut flow = self.0.flow.lock().unwrap_or_else(PoisonError::into_inner);
        if flow.attempt != attempt {
            return false;
        }
        flow.token = Some(token.to_owned());
        true
    }

    pub async fn lastfm_auth_start(&self) -> Result<(), RpcError> {
        let client = self.0.lastfm.clone().ok_or_else(unavailable)?;
        if self.phase() == AuthPhase::Connecting {
            return Ok(());
        }
        let attempt = self.reset_flow();
        self.set_phase(AuthPhase::Connecting);
        let token = match client.request_token().await {
            Ok(token) => token,
            Err(error) => {
                let (code, failure) = match &error {
                    ApiError::Retry(_) => ("network", AuthFailure::Network),
                    _ => ("refused", AuthFailure::Refused),
                };
                tracing::warn!(%error, "Last.fm auth start failed");
                if self.is_current(attempt) {
                    self.set_phase(AuthPhase::Error { failure });
                }
                return Err(RpcError::new(code, error.to_string()));
            }
        };
        if !self.keep_token(attempt, &token) {
            return Ok(());
        }
        let url = client.auth_url(&token);
        let phase = match self.0.opener.open_url(&url) {
            Ok(()) => AuthPhase::Waiting,
            Err(error) => {
                tracing::warn!(%error, "Last.fm auth page did not open");
                AuthPhase::Manual { url }
            }
        };
        self.set_phase(phase);
        self.spawn_auth_poll(attempt);
        Ok(())
    }

    pub fn lastfm_auth_cancel(&self) {
        self.reset_flow();
        self.set_phase(AuthPhase::Idle);
    }

    pub async fn lastfm_auth_check(&self) -> Result<bool, RpcError> {
        let client = self.0.lastfm.clone().ok_or_else(unavailable)?;
        let _one_at_a_time = self.0.checking.lock().await;
        let (attempt, token) = {
            let flow = self.0.flow.lock().unwrap_or_else(PoisonError::into_inner);
            (flow.attempt, flow.token.clone())
        };
        let token = token.ok_or_else(expired)?;
        let (name, key) = match client.session(&token).await {
            Ok(session) => session,
            Err(ApiError::Pending) => return Ok(false),
            Err(ApiError::Session) => {
                if self.is_current(attempt) {
                    self.reset_flow();
                    self.set_phase(AuthPhase::Error {
                        failure: AuthFailure::Failed,
                    });
                }
                return Err(expired());
            }
            Err(error) => return Err(RpcError::new("retry", error.to_string())),
        };
        let profile = client.profile(&name).await.unwrap_or(Profile {
            name,
            ..Profile::default()
        });
        if !self.is_current(attempt) {
            return Ok(false);
        }
        self.reset_flow();
        self.set_phase(AuthPhase::Idle);
        self.connect_lastfm(key, profile).await;
        Ok(true)
    }

    async fn lastfm_auth_check_weak(weak: &Weak<Inner>) {
        let (client, checking) = {
            let Some(inner) = weak.upgrade() else { return };
            let Some(client) = inner.lastfm.clone() else {
                return;
            };
            (client, Arc::clone(&inner.checking))
        };
        let _one_at_a_time = checking.lock().await;
        let (attempt, token) = {
            let Some(inner) = weak.upgrade() else { return };
            let flow = inner.flow.lock().unwrap_or_else(PoisonError::into_inner);
            (flow.attempt, flow.token.clone())
        };
        let Some(token) = token else { return };
        let (name, key) = match client.session(&token).await {
            Ok(session) => session,
            Err(ApiError::Pending) => return,
            Err(ApiError::Session) => {
                if let Some(inner) = weak.upgrade() {
                    let scrobbler = Scrobbler(inner);
                    if scrobbler.is_current(attempt) {
                        scrobbler.reset_flow();
                        scrobbler.set_phase(AuthPhase::Error {
                            failure: AuthFailure::Failed,
                        });
                    }
                }
                return;
            }
            Err(_) => return,
        };
        if weak.strong_count() == 0 {
            return;
        }
        let profile = client.profile(&name).await.unwrap_or(Profile {
            name,
            ..Profile::default()
        });
        let Some(inner) = weak.upgrade() else { return };
        let scrobbler = Scrobbler(inner);
        if !scrobbler.is_current(attempt) {
            return;
        }
        scrobbler.reset_flow();
        scrobbler.set_phase(AuthPhase::Idle);
        scrobbler.apply_lastfm(key, profile);
    }

    fn spawn_auth_poll(&self, attempt: u64) {
        let weak = Arc::downgrade(&self.0);
        let timing = self.0.timing;
        let deadline = Instant::now() + timing.auth_timeout;
        let handle = self
            .0
            .runtime
            .spawn(async move {
                loop {
                    tokio::time::sleep(timing.auth_poll).await;
                    let should_check = {
                        let Some(inner) = weak.upgrade() else { return };
                        let scrobbler = Scrobbler(inner);
                        if !scrobbler.is_current(attempt) {
                            return;
                        }
                        if Instant::now() > deadline {
                            scrobbler.reset_flow();
                            scrobbler.set_phase(AuthPhase::Error {
                                failure: AuthFailure::Timeout,
                            });
                            return;
                        }
                        true
                    };
                    if should_check {
                        Self::lastfm_auth_check_weak(&weak).await;
                    }
                }
            })
            .abort_handle();
        let mut flow = self.0.flow.lock().unwrap_or_else(PoisonError::into_inner);
        if flow.attempt == attempt {
            if let Some(prev) = flow.poll.replace(handle) {
                prev.abort();
            }
        } else {
            handle.abort();
        }
    }
}
