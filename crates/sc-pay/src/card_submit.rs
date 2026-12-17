use std::sync::{Arc, Weak};

use sc_pay_card::{Card, CardError, Outcome};

use crate::error::{PayCardFailure, card_failure_of_reason, card_token_failure};
use crate::link_views::{PayCardField, PayCardLinkPhase, PayCardWorkerPhase};
use crate::state::{Inner, Pay};

impl Pay {
    pub async fn submit_card(&self, mut card: Card) {
        let tz = self.tz();
        let (year, month) = self.0.clock.now_ym(tz);
        let tidy_err = card.tidy(year, month).err();
        let (generation, session_id) = {
            let mut st = self.lock();
            if st.card_link.phase != PayCardLinkPhase::Form {
                return;
            }
            let Some(session_id) = st.tasks.card_session_id else {
                return;
            };
            if let Some(err) = tidy_err {
                let field = match err {
                    CardError::Number => PayCardField::Number,
                    CardError::Expiry => PayCardField::Expiry,
                    CardError::Cvv => PayCardField::Cvv,
                };
                st.card_link.invalid_fields = vec![field];
                drop(st);
                self.publish_card_link();
                return;
            }
            let last4 = card.last4();
            st.tasks.held_card = Some(card.clone_secret());
            st.card_link.phase = PayCardLinkPhase::Working;
            st.card_link.worker_phase = Some(PayCardWorkerPhase::Sending);
            st.card_link.via_3ds = false;
            st.card_link.invalid_fields.clear();
            st.card_link.failure = None;
            st.card_link.resendable = false;
            st.card_link.held_last4 = last4;
            (st.tasks.card_gen, session_id)
        };
        self.publish_card_link();

        let weak = Arc::downgrade(&self.0);
        let runner = self.0.runner.clone();
        let client = self.0.client.clone();
        let handle = self.0.runtime.spawn(async move {
            run_card_submit_weak(weak, runner, client, tz, generation, session_id, card).await;
        });
        let mut st = self.lock();
        if st.tasks.card_gen == generation {
            st.tasks.card_link = Some(handle.abort_handle());
        } else {
            handle.abort();
        }
    }
}

async fn run_card_submit_weak(
    weak: Weak<Inner>,
    runner: Arc<crate::runner::CardRunner>,
    client: crate::client::PayClient,
    tz: i32,
    generation: u64,
    session_id: i64,
    card: Card,
) {
    let outcome = match runner.submit(card, tz).await {
        Ok(outcome) => outcome,
        Err(_) => {
            runner.close();
            if let Some(inner) = weak.upgrade() {
                Pay(inner, None).fail_card_link(generation, PayCardFailure::Network);
            }
            let _ = client
                .bind_cancel(session_id, Some(PayCardFailure::Network.cancel_reason()))
                .await;
            return;
        }
    };
    let active = weak
        .upgrade()
        .is_some_and(|inner| Pay(inner, None).lock().tasks.card_gen == generation);
    if !active {
        return;
    }
    match outcome {
        Outcome::Invalid { field } => {
            let mapped = match field.as_str() {
                "number" => PayCardField::Number,
                "expiry" => PayCardField::Expiry,
                _ => PayCardField::Cvv,
            };
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let pay = Pay(inner, None);
            {
                let mut st = pay.lock();
                st.card_link.phase = PayCardLinkPhase::Form;
                st.card_link.worker_phase = None;
                st.card_link.invalid_fields = vec![mapped];
            }
            pay.publish_card_link();
        }
        Outcome::Failed { reason } => {
            let failure = card_failure_of_reason(&reason);
            runner.close();
            if let Some(inner) = weak.upgrade() {
                Pay(inner, None).fail_card_link(generation, failure);
            }
            let _ = client.bind_cancel(session_id, Some(&reason)).await;
        }
        Outcome::Token { token } => {
            let first = match client.bind_token(session_id, &token).await {
                Ok(step) => step,
                Err(error) => {
                    let failure = card_token_failure(&error);
                    runner.close();
                    if let Some(inner) = weak.upgrade() {
                        Pay(inner, None).fail_card_link(generation, failure);
                    }
                    let _ = client
                        .bind_cancel(session_id, Some(failure.cancel_reason()))
                        .await;
                    return;
                }
            };
            Pay::follow_card_bind_weak(weak, generation, session_id, Some(first), None).await;
        }
        Outcome::Page { page_url } => {
            Pay::follow_card_bind_weak(weak, generation, session_id, None, Some(page_url)).await;
        }
        Outcome::Succeeded { .. } | Outcome::Pending { .. } => {
            Pay::follow_card_bind_weak(weak, generation, session_id, None, None).await;
        }
        Outcome::Qr { .. } | Outcome::Open { .. } => {
            runner.close();
            if let Some(inner) = weak.upgrade() {
                Pay(inner, None).fail_card_link(generation, card_failure_of_reason("bad_state"));
            }
            let _ = client.bind_cancel(session_id, Some("bad_state")).await;
        }
    }
}
