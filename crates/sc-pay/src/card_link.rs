use sc_pay_card::Card;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::{PayCardFailure, card_start_failure, trial_refusal_of_code};
use crate::link_views::{PayCardLinkPhase, PayCardLinkView};
use crate::state::Pay;
use crate::types::{PayMethodId, PayStep};
use crate::wire::BindStartPayload;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum PayCardRetryMode {
    Same,
    Edit,
    Fresh,
}

impl Pay {
    pub async fn start_card_link(&self, method: PayMethodId, trial: bool, for_checkout: bool) {
        let (generation, prev_session, held_last4) = {
            let mut st = self.lock();
            st.tasks.stop_card();
            st.tasks.card_gen += 1;
            let prev = st.tasks.card_session_id.take();
            let held = st.tasks.held_card.as_ref().and_then(Card::last4);
            st.chooser.step = PayStep::Card;
            st.card_link = PayCardLinkView {
                phase: PayCardLinkPhase::Starting,
                method: Some(method),
                trial,
                for_checkout,
                held_last4: held.clone(),
                ..PayCardLinkView::default()
            };
            (st.tasks.card_gen, prev, held)
        };
        self.0.runner.close();
        self.publish_chooser();
        self.publish_card_link();
        if let Some(old_id) = prev_session {
            let _ = self.0.client.bind_cancel(old_id, None).await;
            if self.lock().tasks.card_gen != generation {
                return;
            }
        }

        match self.0.client.bind_start(method, trial).await {
            Ok(BindStartPayload::Granted { trial: grant }) => {
                {
                    let mut st = self.lock();
                    if st.tasks.card_gen != generation {
                        return;
                    }
                    st.tasks.held_card = None;
                    st.card_link.phase = PayCardLinkPhase::Linked;
                    st.card_link.held_last4 = None;
                    st.card_link.trial_outcome =
                        Some(crate::status::PayTrialOutcome::Granted { grant });
                    st.chooser.step = PayStep::Success;
                }
                self.publish_card_link();
                self.publish_chooser();
                self.refresh_binds().await;
                self.sync_after_entitlement_change(false).await;
            }
            Ok(BindStartPayload::Open {
                session_id,
                runner: Some(runner),
                ..
            }) => {
                if self.lock().tasks.card_gen != generation {
                    let _ = self.0.client.bind_cancel(session_id, None).await;
                    return;
                }
                let runner = *runner;
                if let Err(code) = self
                    .0
                    .runner
                    .open(runner.bundle, runner.params, self.card_env())
                    .await
                {
                    let reason = if code == "unsupported" {
                        PayCardFailure::Unavailable
                    } else {
                        PayCardFailure::Bundle
                    };
                    let _ = self.0.client.bind_cancel(session_id, Some(code)).await;
                    self.fail_card_link(generation, reason);
                    return;
                }
                let stale = {
                    let mut st = self.lock();
                    let stale = st.tasks.card_gen != generation;
                    if !stale {
                        st.tasks.card_session_id = Some(session_id);
                        st.card_link.phase = PayCardLinkPhase::Form;
                        st.card_link.invalid_fields.clear();
                        st.card_link.held_last4 = held_last4;
                    }
                    stale
                };
                if stale {
                    let _ = self.0.client.bind_cancel(session_id, None).await;
                    return;
                }
                self.publish_card_link();
            }
            Ok(BindStartPayload::Open {
                session_id,
                runner: None,
                ..
            }) => {
                let _ = self
                    .0
                    .client
                    .bind_cancel(session_id, Some("no_runner"))
                    .await;
                self.fail_card_link(generation, PayCardFailure::Unavailable);
            }
            Err(error) => {
                if self.lock().tasks.card_gen != generation {
                    return;
                }
                if let Some(refusal) = trial_refusal_of_code(error.code()) {
                    {
                        let mut st = self.lock();
                        st.card_link.phase = PayCardLinkPhase::Refused;
                        st.card_link.trial_refusal = Some(refusal);
                        st.chooser.trial_blocked = Some(refusal);
                        st.chooser.step = PayStep::Trial;
                    }
                    self.publish_card_link();
                    self.publish_chooser();
                    self.refresh_binds().await;
                    self.sync_after_entitlement_change(false).await;
                } else {
                    self.fail_card_link(generation, card_start_failure(&error));
                }
            }
        }
    }

    pub async fn retry_card_link(&self, mode: PayCardRetryMode) {
        let (method, trial, for_checkout, held) = {
            let mut st = self.lock();
            if mode == PayCardRetryMode::Fresh {
                st.tasks.held_card = None;
            }
            let held = if mode == PayCardRetryMode::Same {
                st.tasks.held_card.as_ref().map(Card::clone_secret)
            } else {
                None
            };
            (
                st.card_link.method.unwrap_or(PayMethodId::CardRu),
                st.card_link.trial,
                st.card_link.for_checkout,
                held,
            )
        };
        self.start_card_link(method, trial, for_checkout).await;
        if let Some(card) = held {
            self.submit_card(card).await;
        }
    }

    pub async fn cancel_card_link(&self) {
        let session_id = {
            let mut st = self.lock();
            st.tasks.stop_card();
            st.tasks.card_gen += 1;
            st.tasks.held_card = None;
            let session_id = st.tasks.card_session_id.take();
            let trial = st.card_link.trial;
            let for_checkout = st.card_link.for_checkout;
            st.card_link = PayCardLinkView::default();
            st.chooser.step = if for_checkout {
                PayStep::Method
            } else if trial {
                PayStep::Trial
            } else {
                PayStep::Manage
            };
            session_id
        };
        self.0.runner.close();
        if let Some(id) = session_id {
            let _ = self.0.client.bind_cancel(id, Some("closed")).await;
        }
        self.publish_card_link();
        self.publish_chooser();
        self.refresh_binds().await;
    }
}
