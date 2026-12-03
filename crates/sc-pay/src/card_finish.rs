use std::sync::Weak;

use crate::chooser::purchase_now;
use crate::error::{PayCardFailure, PayTrialRefusal};
use crate::link_views::PayCardLinkPhase;
use crate::state::{Inner, Pay, stop};
use crate::status::PayTrialOutcome;
use crate::types::PayStep;

impl Pay {
    pub(crate) async fn finish_card_linked_weak(
        weak: Weak<Inner>,
        generation: u64,
        outcome: Option<PayTrialOutcome>,
    ) {
        let (trial, for_checkout) = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let pay = Pay(inner, None);
            let (trial, for_checkout) = {
                let mut st = pay.lock();
                if st.tasks.card_gen != generation {
                    return;
                }
                stop(&mut st.tasks.card_page);
                st.tasks.card_session_id = None;
                st.tasks.held_card = None;
                st.card_link.phase = PayCardLinkPhase::Linked;
                st.card_link.worker_phase = None;
                st.card_link.held_last4 = None;
                st.card_link.trial_outcome = outcome.clone();
                let trial = st.card_link.trial;
                let for_checkout = st.card_link.for_checkout;
                if trial {
                    match &outcome {
                        Some(PayTrialOutcome::Granted { .. }) => {
                            st.chooser.step = PayStep::Success;
                        }
                        Some(PayTrialOutcome::Refused { refusal }) => {
                            st.chooser.trial_blocked = Some(*refusal);
                            st.chooser.step = PayStep::Trial;
                        }
                        None => {
                            st.chooser.trial_blocked = Some(PayTrialRefusal::Failed);
                            st.chooser.step = PayStep::Trial;
                        }
                    }
                } else if !for_checkout {
                    st.chooser.step = PayStep::Manage;
                }
                (trial, for_checkout)
            };
            pay.0.runner.close();
            pay.publish_card_link();
            pay.publish_chooser();
            (trial, for_checkout)
        };
        Pay::refresh_binds_weak(weak.clone()).await;
        if trial {
            Pay::sync_after_entitlement_change_weak(weak, false).await;
        } else if for_checkout {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let pay = Pay(inner, None);
            let purchase = {
                let mut st = pay.lock();
                if st.tasks.card_gen != generation {
                    return;
                }
                st.chooser.step = PayStep::Method;
                purchase_now(&st.chooser, &pay.chooser_env(&st))
            };
            pay.publish_chooser();
            if let Some(purchase) = purchase {
                pay.place_order(purchase, 0).await;
            }
        }
    }

    pub(crate) fn fail_card_link(&self, generation: u64, failure: PayCardFailure) {
        {
            let mut st = self.lock();
            if st.tasks.card_gen != generation {
                return;
            }
            stop(&mut st.tasks.card_page);
            st.tasks.card_session_id = None;
            st.card_link.phase = PayCardLinkPhase::Failed;
            st.card_link.worker_phase = None;
            st.card_link.failure = Some(failure);
            st.card_link.resendable = failure.resendable();
        }
        self.publish_card_link();
    }
}
