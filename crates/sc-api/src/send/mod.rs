mod codec;
mod outcome;

use std::time::Duration;

use sc_net::trace::new_trace;
use sc_net::{FetchRequest, NetKind, Tier};
use serde::de::DeserializeOwned;
use tokio::time::Instant;

use self::codec::{decode, error_class, reportable, url_of};
use crate::api::Api;
use crate::call::Call;
use crate::error::ApiError;
use crate::event::ApiEvent;
use crate::hosts::HostVerdict;
use crate::route::{self, DOWN_HOST_BUDGET, Host};
use crate::stream::Live;

const SESSION_HEADER: &str = "x-session-id";

pub(crate) struct Trip<'a> {
    pub(crate) call: &'a Call,
    pub(crate) stall: Option<Duration>,
    trace: String,
    pub(super) token: Option<String>,
    pub(super) premium: bool,
    pub(super) last_error: Option<ApiError>,
    pub(super) main_refused: bool,
    pub(super) rejection: Option<ApiError>,
}

pub(crate) struct Answer {
    pub(crate) status: u16,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
    pub(crate) took: Duration,
    pub(crate) live: Option<Live>,
}

impl Api {
    pub async fn call<T: DeserializeOwned>(&self, call: Call) -> Result<T, ApiError> {
        let answer = self.send(&call, None).await?;
        decode(&answer.body)
    }

    pub(crate) async fn send(
        &self,
        call: &Call,
        stall: Option<Duration>,
    ) -> Result<Answer, ApiError> {
        let session = self.session();
        let hosts = self
            .book()
            .facts(Instant::now(), session.as_ref())
            .hosts(&call.path);
        let mut trip = Trip {
            call,
            stall,
            trace: new_trace(),
            token: session.as_ref().map(|session| session.token.clone()),
            premium: session.as_ref().is_some_and(|session| session.premium),
            last_error: None,
            main_refused: false,
            rejection: None,
        };
        let result = self.across(&mut trip, &hosts).await;
        if let Err(error) = &result
            && reportable(call, error)
        {
            tracing::error!(trace = %trip.trace, path = %call.path, "[Api] request failed: {error}");
            let path = call
                .path
                .split('?')
                .next()
                .unwrap_or(&call.path)
                .to_string();
            self.emit(ApiEvent::RequestFailed {
                service: "api".to_string(),
                path,
                class: error_class(error).to_string(),
                message: error.to_string(),
                trace: trip.trace.clone(),
            });
        }
        result
    }

    async fn across(&self, trip: &mut Trip<'_>, hosts: &[Host]) -> Result<Answer, ApiError> {
        let base_budget = trip
            .call
            .timeout
            .unwrap_or_else(|| route::budget(&trip.call.path));
        for (at, &host) in hosts.iter().enumerate() {
            let last = at + 1 == hosts.len();
            let budget = self.host_budget(trip.call, host, base_budget);
            let down = self.book().verdict(host) == HostVerdict::Down;
            let limit = if down || trip.rejection.is_some() {
                budget.min(DOWN_HOST_BUDGET)
            } else {
                budget
            };
            let started = Instant::now();
            let tried = self.attempt(trip, host, limit).await;
            let took = started.elapsed();
            let done = match tried {
                Ok(answer) => self.answered(trip, host, last, Answer { took, ..answer }),
                Err(error) => self.failed(trip, host, last, error, took),
            };
            if let Some(result) = done {
                return result;
            }
        }
        Err(trip.last_error.take().unwrap_or_else(|| ApiError::Net {
            kind: NetKind::Other,
            message: "no host to ask".to_string(),
        }))
    }

    fn host_budget(&self, call: &Call, host: Host, default: Duration) -> Duration {
        let Some(pro) = call.pro_timeout else {
            return default;
        };
        let url = url_of(self.base(host), call);
        let starts_pro = self
            .0
            .net
            .edge()
            .plan(&url)
            .first()
            .is_some_and(|hop| hop.tier == Tier::Pro);
        if starts_pro { pro } else { default }
    }

    pub(crate) fn request(&self, trip: &Trip<'_>, host: Host, limit: Duration) -> FetchRequest {
        let call = trip.call;
        let mut headers = call.headers.clone();
        if let Some(token) = &trip.token
            && !call.has_header(SESSION_HEADER)
        {
            headers.push((SESSION_HEADER.to_string(), token.clone()));
        }
        if call.body.is_some() && !call.has_header("content-type") {
            headers.push(("content-type".to_string(), "application/json".to_string()));
        }
        FetchRequest {
            id: self.next_id(),
            url: url_of(self.base(host), call),
            method: call.method.to_string(),
            headers,
            body: call.body.clone().map(Into::into),
            timeout_ms: Some(limit.as_millis() as u64),
            route: None,
            long_poll: call.long_poll,
            trace: Some(trip.trace.clone()),
        }
    }
}

#[cfg(test)]
mod tests;
