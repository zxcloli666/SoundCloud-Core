use crate::chooser::purchase_now;
use crate::error::{PaySbpFailure, PayTrialRefusal, sbp_start_failure, trial_refusal_of_code};
use crate::format::qr_matrix;
use crate::link_views::{PaySbpLinkPhase, PaySbpLinkView};
use crate::state::{Pay, stop};
use crate::status::PayTrialOutcome;
use crate::types::{PayMethodId, PayStep};
use crate::wire::{BindStartPayload, PayQrPayload};

const PNG_PREFIX: &str = "data:image/png;base64,";

impl Pay {
    pub async fn start_sbp_link(&self, method: PayMethodId, trial: bool, for_checkout: bool) {
        self.begin_sbp_link(method, trial, for_checkout, false)
            .await;
    }

    pub async fn relink_sbp(&self) {
        let (method, trial, for_checkout, generation) = {
            let st = self.lock();
            (
                st.sbp_link.method.unwrap_or(PayMethodId::Sbp),
                st.sbp_link.trial,
                st.sbp_link.for_checkout,
                st.tasks.sbp_gen,
            )
        };
        if let Err(error) = self.0.client.bind_remove(method).await {
            self.fail_sbp_link(generation, sbp_start_failure(&error));
            return;
        }
        self.refresh_binds().await;
        if self.lock().tasks.sbp_gen != generation {
            return;
        }
        self.begin_sbp_link(method, trial, for_checkout, true).await;
    }

    pub async fn cancel_sbp_link(&self) {
        let session_id = {
            let mut st = self.lock();
            stop(&mut st.tasks.sbp_link);
            st.tasks.sbp_gen += 1;
            let session_id = st.tasks.sbp_session_id.take();
            let trial = st.sbp_link.trial;
            let for_checkout = st.sbp_link.for_checkout;
            st.sbp_link = PaySbpLinkView::default();
            st.chooser.step = if for_checkout {
                PayStep::Method
            } else if trial {
                PayStep::Trial
            } else {
                PayStep::Manage
            };
            session_id
        };
        if let Some(id) = session_id {
            let _ = self.0.client.bind_cancel(id, None).await;
        }
        self.publish_sbp_link();
        self.publish_chooser();
        self.refresh_binds().await;
    }

    async fn begin_sbp_link(
        &self,
        method: PayMethodId,
        trial: bool,
        for_checkout: bool,
        relinked: bool,
    ) {
        let (generation, prev_session) = {
            let mut st = self.lock();
            stop(&mut st.tasks.sbp_link);
            st.tasks.sbp_gen += 1;
            let prev = st.tasks.sbp_session_id.take();
            st.chooser.step = PayStep::Sbp;
            st.sbp_link = PaySbpLinkView {
                phase: PaySbpLinkPhase::Starting,
                method: Some(method),
                trial,
                for_checkout,
                relinked,
                ..PaySbpLinkView::default()
            };
            (st.tasks.sbp_gen, prev)
        };
        self.publish_chooser();
        self.publish_sbp_link();
        if let Some(old_id) = prev_session {
            let _ = self.0.client.bind_cancel(old_id, None).await;
            if self.lock().tasks.sbp_gen != generation {
                return;
            }
        }

        match self.0.client.bind_start(method, trial).await {
            Ok(BindStartPayload::Granted { trial: grant }) => {
                {
                    let mut st = self.lock();
                    if st.tasks.sbp_gen != generation {
                        return;
                    }
                    st.sbp_link.phase = PaySbpLinkPhase::Linked;
                    st.sbp_link.trial_outcome = Some(PayTrialOutcome::Granted { grant });
                    st.chooser.step = PayStep::Success;
                }
                self.publish_sbp_link();
                self.publish_chooser();
                self.refresh_binds().await;
                self.sync_after_entitlement_change(false).await;
            }
            Ok(BindStartPayload::Open {
                session_id,
                expires_at,
                qr,
                ..
            }) => {
                let stale = {
                    let mut st = self.lock();
                    if st.tasks.sbp_gen != generation {
                        true
                    } else {
                        st.tasks.sbp_session_id = Some(session_id);
                        st.sbp_link.phase = PaySbpLinkPhase::Waiting;
                        st.sbp_link.expires_at = Some(expires_at);
                        apply_qr(&mut st.sbp_link, qr);
                        false
                    }
                };
                if stale {
                    let _ = self.0.client.bind_cancel(session_id, None).await;
                    return;
                }
                self.publish_sbp_link();
                self.spawn_sbp_poll(generation, session_id);
            }
            Err(error) => {
                if self.lock().tasks.sbp_gen != generation {
                    return;
                }
                if let Some(refusal) = trial_refusal_of_code(error.code()) {
                    {
                        let mut st = self.lock();
                        st.sbp_link.phase = PaySbpLinkPhase::Refused;
                        st.sbp_link.trial_refusal = Some(refusal);
                        st.chooser.trial_blocked = Some(refusal);
                        st.chooser.step = PayStep::Trial;
                    }
                    self.publish_sbp_link();
                    self.publish_chooser();
                    self.refresh_binds().await;
                    self.sync_after_entitlement_change(false).await;
                } else {
                    self.fail_sbp_link(generation, sbp_start_failure(&error));
                }
            }
        }
    }

    pub(crate) async fn finish_sbp_linked(
        &self,
        generation: u64,
        outcome: Option<PayTrialOutcome>,
    ) {
        let (trial, for_checkout) = {
            let mut st = self.lock();
            if st.tasks.sbp_gen != generation {
                return;
            }
            st.tasks.sbp_session_id = None;
            st.sbp_link.phase = PaySbpLinkPhase::Linked;
            st.sbp_link.trial_outcome = outcome.clone();
            let trial = st.sbp_link.trial;
            let for_checkout = st.sbp_link.for_checkout;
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
        self.publish_sbp_link();
        self.publish_chooser();
        self.refresh_binds().await;
        if trial {
            self.sync_after_entitlement_change(false).await;
        } else if for_checkout {
            let purchase = {
                let mut st = self.lock();
                if st.tasks.sbp_gen != generation {
                    return;
                }
                st.chooser.step = PayStep::Method;
                purchase_now(&st.chooser, &self.chooser_env(&st))
            };
            self.publish_chooser();
            if let Some(purchase) = purchase {
                self.place_order(purchase, 0).await;
            }
        }
    }

    pub(crate) fn fail_sbp_link(&self, generation: u64, failure: PaySbpFailure) {
        {
            let mut st = self.lock();
            if st.tasks.sbp_gen != generation {
                return;
            }
            st.tasks.sbp_session_id = None;
            st.sbp_link.phase = PaySbpLinkPhase::Failed;
            st.sbp_link.failure = Some(failure);
        }
        self.publish_sbp_link();
    }
}

pub(crate) fn apply_qr(view: &mut PaySbpLinkView, qr: Option<PayQrPayload>) {
    let Some(qr) = qr else {
        return;
    };
    let matrix = if qr.png.starts_with(PNG_PREFIX) {
        None
    } else {
        qr_matrix(&qr.uri)
    };
    view.qr_uri = Some(qr.uri);
    view.qr_png = if qr.png.is_empty() {
        None
    } else {
        Some(qr.png)
    };
    view.qr_matrix = matrix;
}
