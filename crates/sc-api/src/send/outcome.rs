use std::time::Duration;

use sc_net::{NetFailure, NetKind};

use super::codec::{short, unreachable};
use super::{Answer, Trip};
use crate::api::Api;
use crate::call::Call;
use crate::error::{self, ApiError};
use crate::event::{ApiEvent, Refusal};
use crate::hosts::HostVerdict;
use crate::pacing;
use crate::route::{self, Host, SUBSCRIPTION_PATH};

pub(super) type Done = Option<Result<Answer, ApiError>>;

impl Api {
    pub(super) fn answered(
        &self,
        trip: &mut Trip<'_>,
        host: Host,
        last: bool,
        answer: Answer,
    ) -> Done {
        let call = trip.call;
        let status = answer.status;
        let error = (!(200..300).contains(&status)).then(|| ApiError::Status {
            status,
            body: String::from_utf8_lossy(&answer.body).into_owned(),
            retry_after: error::retry_after(&answer.headers),
        });
        let served = status < 500
            || error
                .as_ref()
                .is_some_and(|error| error.quiet() || error.refresh_pending());
        if served {
            self.mark_healthy(host);
        } else {
            let shed = error.as_ref().and_then(ApiError::shed);
            self.mark_unhealthy(
                host,
                shed.map(|seconds| pacing::retry_after(seconds, fastrand::f64())),
            );
        }
        if host == Host::Main
            && route::bad_main_sample(&call.path, served, answer.took, call.long_poll)
        {
            self.note_main_bad();
        }
        if host == Host::Main || trip.premium {
            self.confirm_online();
        }
        let Some(error) = error else {
            if trip.main_refused && host != Host::Main {
                tracing::info!(
                    "[Host] main refused {}, star served the same session: moving to star",
                    call.label()
                );
                self.mark_main_degraded();
            }
            self.note_success(trip.token.is_some());
            return Some(Ok(answer));
        };
        self.refused(trip, host, last, error)
    }

    fn refused(&self, trip: &mut Trip<'_>, host: Host, last: bool, error: ApiError) -> Done {
        let call = trip.call;
        let status = error.status().unwrap_or_default();
        let star_deny = host == Host::Star && status == 403;
        if star_deny && call.path != SUBSCRIPTION_PATH {
            self.emit(ApiEvent::PremiumSuspect);
        }
        if call.silent.contains(&status) || error.quiet() || error.refresh_pending() {
            return Some(Err(error));
        }
        if status == 401 && trip.rejection.is_none() {
            trip.rejection = Some(error.clone());
        }
        if !last
            && route::fails_over(status)
            && route::replayable(&call.path, &call.method, status, error.body())
        {
            tracing::info!(
                "[Host] {}: {} -> {status}, trying the next host",
                call.label(),
                host.label()
            );
            trip.main_refused |= host == Host::Main;
            trip.last_error = Some(error);
            return None;
        }
        let verdict = match &trip.rejection {
            Some(rejection) if star_deny => rejection.clone(),
            _ => error.clone(),
        };
        tracing::warn!(
            "[Api] HTTP {} {} on {}: {}",
            verdict.status().unwrap_or_default(),
            call.label(),
            host.label(),
            short(verdict.body())
        );
        if verdict.rate_limited() {
            self.note_rate_limit();
            return Some(Err(verdict));
        }
        if verdict.status() == Some(401) {
            self.note_rejected();
            return Some(Err(verdict));
        }
        if !star_deny && !call.quiet && self.shows(call, status) {
            self.emit(ApiEvent::Refused(Refusal::of(call, status, &error)));
        }
        Some(Err(error))
    }

    fn shows(&self, call: &Call, status: u16) -> bool {
        if status >= 500 {
            return self.book().main != HostVerdict::Down;
        }
        status >= 400 && status != 401 && !call.reads()
    }

    pub(super) fn failed(
        &self,
        trip: &mut Trip<'_>,
        host: Host,
        last: bool,
        failure: NetFailure,
        took: Duration,
    ) -> Done {
        let kind = failure.kind;
        let error = ApiError::Net {
            kind,
            message: failure.message,
        };
        if kind == NetKind::Aborted {
            return Some(Err(error));
        }
        self.mark_unhealthy(host, None);
        if host == Host::Main {
            self.note_main_bad();
        }
        if kind == NetKind::Timeout {
            self.note_request_timeout();
        }
        let label = trip.call.label();
        if !last {
            tracing::info!(
                "[Host] {label}: {} did not answer, trying the next host",
                host.label()
            );
            trip.last_error = Some(error);
            return None;
        }
        tracing::warn!(
            "[Api] HTTP FAIL {label} on {} after {} ms: {error}",
            host.label(),
            took.as_millis()
        );
        if let Some(rejection) = trip.rejection.take() {
            tracing::info!(
                "[Host] {label}: no second opinion from {}, keeping the 401",
                host.label()
            );
            self.note_rejected();
            return Some(Err(rejection));
        }
        if unreachable(kind) {
            self.note_unreachable();
        }
        Some(Err(error))
    }
}
