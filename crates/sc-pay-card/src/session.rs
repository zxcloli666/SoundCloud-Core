use std::sync::Arc;

use serde_json::Value;

use crate::bundle::{self, Bundle, Flow, Keys, Reject};
use crate::card::Card;
use crate::fetch::Fetch;
use crate::guard;
use crate::outcome::{Outcome, Reply};
use crate::sandbox::{self, Inputs, Job, Limits, RunError};
use crate::serial::SerialStore;

const LANGUAGE_LEN: usize = 35;
const FALLBACK_LANGUAGE: &str = "en-US";
const PARAMS_LEN: usize = 16 * 1024;
const TZ_RANGE: std::ops::RangeInclusive<i32> = -840..=840;

#[derive(Clone, Debug)]
pub struct Env {
    pub language: String,
    pub tz_offset: i32,
}

#[derive(Clone)]
pub struct Session {
    inner: Arc<Inner>,
}

struct Inner {
    entry: String,
    flow: Flow,
    script: String,
    hosts: Vec<String>,
    page_hosts: Vec<String>,
    qr_hosts: Vec<String>,
    params: Value,
    env: Env,
    fetch: Arc<dyn Fetch>,
}

pub fn open(
    bundle: Bundle,
    params: Value,
    env: Env,
    keys: &Keys,
    serials: &SerialStore,
    now: i64,
    fetch: Arc<dyn Fetch>,
) -> Result<Session, Reject> {
    bundle::check(&bundle, keys, now, serials.highest())?;
    if !params.is_object() || params.to_string().len() > PARAMS_LEN {
        return Err(Reject::Params);
    }
    serials
        .record(bundle.serial)
        .map_err(|_| Reject::SerialNotSaved)?;
    Ok(Session {
        inner: Arc::new(Inner {
            entry: bundle.entry,
            flow: bundle.flow,
            script: bundle.script,
            hosts: bundle.allowed_hosts,
            page_hosts: bundle.page_hosts,
            qr_hosts: bundle.qr_hosts,
            params,
            env: Env {
                language: language(&env.language).to_string(),
                tz_offset: if TZ_RANGE.contains(&env.tz_offset) {
                    env.tz_offset
                } else {
                    0
                },
            },
            fetch,
        }),
    })
}

impl Session {
    pub fn flow(&self) -> Flow {
        self.inner.flow
    }

    pub fn entry(&self) -> &str {
        &self.inner.entry
    }

    pub fn takes_page(&self, url: &str) -> bool {
        guard::page_on(url, &self.inner.page_hosts)
    }

    pub async fn call(&self, action: &'static str) -> Result<Outcome, RunError> {
        if self.flow() != Flow::Order || !matches!(action, "start" | "poll" | "refresh") {
            return Err(RunError::Sandbox("flow".into()));
        }
        let reply = self.run(action, None, None).await?;
        Ok(Outcome::read(
            reply,
            &self.inner.page_hosts,
            &self.inner.qr_hosts,
        ))
    }

    pub async fn submit(&self, card: Card) -> Result<Outcome, RunError> {
        if self.flow() != Flow::CardForm {
            return Err(RunError::Sandbox("flow".into()));
        }
        let reply = self.run("submit", Some(card), None).await?;
        Ok(Outcome::read(
            reply,
            &self.inner.page_hosts,
            &self.inner.qr_hosts,
        ))
    }

    pub async fn navigate(&self, url: String) -> Result<Option<Outcome>, RunError> {
        let reply = self.run("navigate", None, Some(url)).await?;
        Ok(Outcome::on_page(reply))
    }

    async fn run(
        &self,
        action: &'static str,
        card: Option<Card>,
        url: Option<String>,
    ) -> Result<Reply, RunError> {
        let inner = self.inner.clone();
        tokio::task::spawn_blocking(move || inner.run(action, card, url))
            .await
            .map_err(|_| RunError::Sandbox("worker".into()))?
    }
}

impl Inner {
    fn run(
        &self,
        action: &str,
        card: Option<Card>,
        url: Option<String>,
    ) -> Result<Reply, RunError> {
        let job = Job {
            script: &self.script,
            inputs: Inputs {
                action,
                params: &self.params,
                language: &self.env.language,
                tz_offset: self.env.tz_offset,
                card: card.as_ref(),
                url: url.as_deref(),
            },
            hosts: &self.hosts,
            fetch: self.fetch.clone(),
            limits: Limits::default(),
        };
        sandbox::run::<Reply>(job).map_err(|error| redacted(error, card.as_ref()))
    }
}

fn language(raw: &str) -> &str {
    let clean = !raw.is_empty()
        && raw.len() <= LANGUAGE_LEN
        && raw.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if clean { raw } else { FALLBACK_LANGUAGE }
}

fn redacted(error: RunError, card: Option<&Card>) -> RunError {
    let (RunError::Script(text), Some(card)) = (&error, card) else {
        return error;
    };
    let clean = card
        .secrets()
        .into_iter()
        .filter(|secret| secret.len() >= 3)
        .fold(text.clone(), |text, secret| text.replace(secret, "***"));
    RunError::Script(clean)
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
