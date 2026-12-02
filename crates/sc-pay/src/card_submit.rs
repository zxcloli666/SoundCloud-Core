use sc_pay_card::{Card, Outcome};

use crate::error::{PayCardFailure, card_failure_of_reason, card_token_failure};
use crate::link_views::{PayCardField, PayCardLinkPhase, PayCardWorkerPhase};
use crate::state::Pay;

impl Pay {
    pub async fn submit_card(&self, card: Card) {
        let (generation, session_id) = {
            let mut st = self.lock();
            if st.card_link.phase != PayCardLinkPhase::Form {
                return;
            }
            let Some(session_id) = st.tasks.card_session_id else {
                return;
            };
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

        let pay = self.detached();
        let handle = self.0.runtime.spawn(async move {
            pay.run_card_submit(generation, session_id, card).await;
        });
        let mut st = self.lock();
        if st.tasks.card_gen == generation {
            st.tasks.card_link = Some(handle.abort_handle());
        } else {
            handle.abort();
        }
    }

    async fn run_card_submit(&self, generation: u64, session_id: i64, card: Card) {
        let outcome = match self.0.runner.submit(card, self.tz()).await {
            Ok(outcome) => outcome,
            Err(_) => {
                self.abort_and_fail_card(generation, session_id, PayCardFailure::Network)
                    .await;
                return;
            }
        };
        if self.lock().tasks.card_gen != generation {
            return;
        }
        match outcome {
            Outcome::Invalid { field } => {
                let mapped = match field.as_str() {
                    "number" => PayCardField::Number,
                    "expiry" => PayCardField::Expiry,
                    _ => PayCardField::Cvv,
                };
                {
                    let mut st = self.lock();
                    st.card_link.phase = PayCardLinkPhase::Form;
                    st.card_link.worker_phase = None;
                    st.card_link.invalid_fields = vec![mapped];
                }
                self.publish_card_link();
            }
            Outcome::Failed { reason } => {
                let failure = card_failure_of_reason(&reason);
                self.abort_and_fail_card_cause(generation, session_id, failure, &reason)
                    .await;
            }
            Outcome::Token { token } => {
                let first = match self.0.client.bind_token(session_id, &token).await {
                    Ok(step) => step,
                    Err(error) => {
                        self.abort_and_fail_card(
                            generation,
                            session_id,
                            card_token_failure(&error),
                        )
                        .await;
                        return;
                    }
                };
                self.follow_card_bind(generation, session_id, Some(first), None)
                    .await;
            }
            Outcome::Page { page_url } => {
                self.follow_card_bind(generation, session_id, None, Some(page_url))
                    .await;
            }
            Outcome::Succeeded { .. } | Outcome::Pending { .. } => {
                self.follow_card_bind(generation, session_id, None, None)
                    .await;
            }
        }
    }
}
