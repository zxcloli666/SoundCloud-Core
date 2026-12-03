use std::sync::{Arc, Weak};
use std::time::Duration;

use sc_api::ApiError;

use super::flow::{Inner, Phone, TTL_MS};
use super::view::PhonePhase;
use super::wire;
use crate::parse::{AuthCallback, parse_auth};

const MAX_SUBMIT_TRIES: u32 = 5;
const DEFAULT_RETRY_S: u64 = 2;

enum Outcome {
    Retry(Duration),
    Expired,
    Failed,
}

impl Phone {
    pub async fn paste(&self, text: &str) {
        let parsed = parse_auth(text);
        let invalid = parsed.is_err();
        let attempt = self.attempt();
        self.edit(attempt, |view| view.paste_invalid = invalid);
        if let Ok(callback) = parsed {
            self.receive(callback).await;
        }
    }

    pub(crate) fn offer(&self, callback: AuthCallback) {
        let weak = Arc::downgrade(&self.0);
        self.0
            .ctx
            .runtime
            .spawn(async move { receive_weak(weak, callback).await });
    }

    pub async fn receive(&self, callback: AuthCallback) {
        receive_weak(Arc::downgrade(&self.0), callback).await;
    }
}

async fn receive_weak(weak: Weak<Inner>, callback: AuthCallback) {
    let (attempt, link, api, clock) = {
        let Some(phone) = weak.upgrade().map(Phone) else {
            return;
        };
        let (attempt, link) = {
            let mut state = phone.state();
            let Some(link) = state.live.clone() else {
                return;
            };
            if state.view.phase != PhonePhase::Waiting || !state.seen.insert(callback.state.clone())
            {
                return;
            }
            (state.attempt, link)
        };
        phone.0.inbox.take_auth(phone.0.ctx.clock.now_ms());
        phone.move_to(PhonePhase::Received);
        (
            attempt,
            link,
            phone.0.api.clone(),
            phone.0.ctx.clock.clone(),
        )
    };
    if submit_weak(
        &weak,
        &api,
        &clock,
        attempt,
        &link.id,
        link.started_at,
        &callback,
    )
    .await
        && let Some(phone) = weak.upgrade().map(Phone)
        && phone.attempt() == attempt
    {
        phone.poll(attempt);
    }
}

async fn submit_weak(
    weak: &Weak<Inner>,
    api: &sc_api::Api,
    clock: &Arc<dyn crate::clock::Clock>,
    attempt: u64,
    id: &str,
    started_at: u64,
    callback: &AuthCallback,
) -> bool {
    let mut tries = 1;
    loop {
        let sent = wire::submit(api, id, &callback.code, &callback.state).await;
        let Err(error) = sent else {
            return true;
        };
        let Some(phone) = weak.upgrade().map(Phone) else {
            return false;
        };
        if phone.attempt() != attempt {
            return false;
        }
        let outcome = outcome_of(&error);
        if let Outcome::Retry(delay) = outcome
            && tries < MAX_SUBMIT_TRIES
            && clock.now_ms() + (delay.as_millis() as u64) < started_at + TTL_MS
        {
            drop(phone);
            tries += 1;
            clock.sleep(delay.as_millis() as u64).await;
            let Some(phone) = weak.upgrade().map(Phone) else {
                return false;
            };
            if phone.attempt() != attempt {
                return false;
            }
            continue;
        }
        tracing::info!(%error, "the phone link callback was refused");
        let next = match outcome {
            Outcome::Expired => PhonePhase::Expired,
            _ => PhonePhase::Failed,
        };
        phone.move_to(next);
        return false;
    }
}

fn outcome_of(error: &ApiError) -> Outcome {
    let code = error.code();
    let code = code.as_deref();
    match (error.status(), code) {
        (Some(503), Some("mobile_link_not_replicated"))
        | (Some(429), Some("mobile_rate_limited")) => Outcome::Retry(Duration::from_secs(
            error.retry_after().unwrap_or(DEFAULT_RETRY_S),
        )),
        (Some(410), Some("mobile_link_expired")) => Outcome::Expired,
        _ => Outcome::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(status: u16, code: &str, retry_after: Option<u64>) -> ApiError {
        ApiError::Status {
            status,
            body: format!(r#"{{"code":"{code}"}}"#),
            retry_after,
        }
    }

    #[test]
    fn only_the_waiting_codes_retry() {
        assert!(matches!(
            outcome_of(&refused(503, "mobile_link_not_replicated", None)),
            Outcome::Retry(delay) if delay == Duration::from_secs(2)
        ));
        assert!(matches!(
            outcome_of(&refused(429, "mobile_rate_limited", Some(9))),
            Outcome::Retry(delay) if delay == Duration::from_secs(9)
        ));
        assert!(matches!(
            outcome_of(&refused(410, "mobile_link_expired", None)),
            Outcome::Expired
        ));
        assert!(matches!(
            outcome_of(&refused(429, "other", None)),
            Outcome::Failed
        ));
        assert!(matches!(
            outcome_of(&refused(500, "mobile_rate_limited", None)),
            Outcome::Failed
        ));
    }
}
