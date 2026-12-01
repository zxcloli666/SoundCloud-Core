use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use sc_pay_card::{Outcome, Session, acceptable_page};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayWindowEnd {
    Done,
    Closed,
    Failed,
}

#[derive(Clone)]
pub struct PayPageJudge {
    session: Session,
    outcome: Arc<Mutex<Option<Outcome>>>,
}

impl PayPageJudge {
    pub(crate) fn new(session: Session) -> Self {
        Self {
            session,
            outcome: Arc::new(Mutex::new(None)),
        }
    }

    pub fn allows(&self, url: &str) -> bool {
        url == "about:blank" || acceptable_page(url)
    }

    pub async fn check(&self, url: String) -> bool {
        match self.session.navigate(url).await {
            Ok(Some(outcome)) => {
                *self.outcome.lock().unwrap_or_else(PoisonError::into_inner) = Some(outcome);
                true
            }
            Ok(None) => false,
            Err(error) => {
                tracing::warn!(code = error.code(), "[Pay] page rule failed");
                false
            }
        }
    }

    pub(crate) fn take_outcome(&self) -> Option<Outcome> {
        self.outcome
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

#[async_trait]
pub trait PayWindow: Send + Sync {
    async fn open(&self, url: String, judge: PayPageJudge) -> PayWindowEnd;

    fn close(&self);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageVisit {
    Result(Outcome),
    Closed,
    Aborted,
    Refused,
    Failed,
}
