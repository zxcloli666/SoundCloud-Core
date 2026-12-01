use crate::chooser::purchase_now;
use crate::error::{ClientError, PayCardFailure, PayTrialRefusal, card_failure_of_reason};
use crate::link_views::{PayCardLinkPhase, PayCardWorkerPhase};
use crate::state::{Pay, stop};
use crate::status::{PayTrialOutcome, trial_outcome};
use crate::types::PayStep;
use crate::window::PageVisit;
use crate::wire::{BindStepPayload, BindStepState};

pub const CARD_POLL_MS: u64 = 2_500;
pub const CARD_LINK_WAIT_MS: u64 = 60_000;
pub const CARD_PAGE_WAIT_MS: u64 = 8 * 60_000;
pub const CARD_CLOSED_GRACE_MS: u64 = 15_000;
const ERRORS_IN_A_ROW: u32 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PageState {
    None,
    Open,
    Done,
    Closed(u64),
    Failed,
}

impl Pay {
    pub(crate) async fn follow_card_bind(
        &self,
        generation: u64,
        session_id: i64,
        first: Option<BindStepPayload>,
        initial_page: Option<String>,
    ) {
        let (page_tx, mut page_rx) = tokio::sync::mpsc::unbounded_channel::<PageVisit>();
        let mut page_state = PageState::None;
        let mut step = first;
        let mut until = self.0.clock.now_ms() + CARD_LINK_WAIT_MS;
        let mut errors: u32 = 0;

        if let Some(url) = initial_page {
            page_state = PageState::Open;
            until = self.0.clock.now_ms() + CARD_PAGE_WAIT_MS;
            self.set_card_worker_phase(generation, PayCardWorkerPhase::Confirm);
            self.spawn_card_page(generation, url, page_tx.clone());
        }

        loop {
            if self.lock().tasks.card_gen != generation {
                self.0.runner.abort();
                return;
            }
            while let Ok(visit) = page_rx.try_recv() {
                match visit {
                    PageVisit::Refused | PageVisit::Failed => page_state = PageState::Failed,
                    PageVisit::Result(_) => {
                        page_state = PageState::Done;
                        until = self.0.clock.now_ms() + CARD_LINK_WAIT_MS;
                        self.set_card_worker_phase(generation, PayCardWorkerPhase::Linking);
                    }
                    PageVisit::Closed | PageVisit::Aborted => {
                        page_state = PageState::Closed(self.0.clock.now_ms());
                        until = self.0.clock.now_ms() + CARD_LINK_WAIT_MS;
                        self.set_card_worker_phase(generation, PayCardWorkerPhase::Linking);
                    }
                }
            }
            if let Some(current) = &step {
                match current.state {
                    BindStepState::Linked => {
                        let outcome =
                            trial_outcome(current.trial.clone(), current.trial_refused.as_deref());
                        self.finish_card_linked(generation, outcome).await;
                        return;
                    }
                    BindStepState::Expired => {
                        self.abort_and_fail_card(generation, session_id, PayCardFailure::Timeout)
                            .await;
                        return;
                    }
                    BindStepState::Failed => {
                        let raw = current.reason.as_deref().unwrap_or_default();
                        let failure = card_failure_of_reason(raw);
                        self.abort_and_fail_card_cause(generation, session_id, failure, raw)
                            .await;
                        return;
                    }
                    BindStepState::Pending => {
                        if let Some(url) = &current.page_url
                            && page_state == PageState::None
                        {
                            page_state = PageState::Open;
                            until = self.0.clock.now_ms() + CARD_PAGE_WAIT_MS;
                            self.set_card_worker_phase(generation, PayCardWorkerPhase::Confirm);
                            self.spawn_card_page(generation, url.clone(), page_tx.clone());
                        } else if page_state == PageState::None {
                            self.set_card_worker_phase(generation, PayCardWorkerPhase::Checking);
                        }
                    }
                }
            }
            if page_state == PageState::Failed {
                self.abort_and_fail_card(generation, session_id, PayCardFailure::Page)
                    .await;
                return;
            }
            if let PageState::Closed(at) = page_state
                && self.0.clock.now_ms().saturating_sub(at) > CARD_CLOSED_GRACE_MS
            {
                self.abort_and_fail_card(generation, session_id, PayCardFailure::Closed)
                    .await;
                return;
            }
            if self.0.clock.now_ms() > until {
                self.abort_and_fail_card(generation, session_id, PayCardFailure::Timeout)
                    .await;
                return;
            }
            self.0.clock.sleep(CARD_POLL_MS).await;
            if self.lock().tasks.card_gen != generation {
                self.0.runner.abort();
                return;
            }
            match self.0.client.bind_step(session_id).await {
                Ok(next) => {
                    step = Some(next);
                    errors = 0;
                }
                Err(ClientError::Status { status: 409, .. }) => {
                    self.abort_and_fail_card(generation, session_id, PayCardFailure::Busy)
                        .await;
                    return;
                }
                Err(_) => {
                    errors += 1;
                    if errors >= ERRORS_IN_A_ROW {
                        self.abort_and_fail_card(generation, session_id, PayCardFailure::Network)
                            .await;
                        return;
                    }
                }
            }
        }
    }

    fn spawn_card_page(
        &self,
        generation: u64,
        url: String,
        tx: tokio::sync::mpsc::UnboundedSender<PageVisit>,
    ) {
        let pay = self.detached();
        let handle = self.0.runtime.spawn(async move {
            if pay.lock().tasks.card_gen != generation {
                return;
            }
            let visit = pay.0.runner.page(&url).await.unwrap_or(PageVisit::Failed);
            let _ = tx.send(visit);
        });
        let mut st = self.lock();
        if st.tasks.card_gen == generation {
            stop(&mut st.tasks.card_page);
            st.tasks.card_page = Some(handle.abort_handle());
        } else {
            handle.abort();
        }
    }

    fn set_card_worker_phase(&self, generation: u64, phase: PayCardWorkerPhase) {
        {
            let mut st = self.lock();
            if st.tasks.card_gen != generation || st.card_link.phase != PayCardLinkPhase::Working {
                return;
            }
            st.card_link.worker_phase = Some(phase);
            if phase == PayCardWorkerPhase::Confirm {
                st.card_link.via_3ds = true;
            }
        }
        self.publish_card_link();
    }

    async fn finish_card_linked(&self, generation: u64, outcome: Option<PayTrialOutcome>) {
        let (trial, for_checkout) = {
            let mut st = self.lock();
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
        self.0.runner.close();
        self.publish_card_link();
        self.publish_chooser();
        self.refresh_binds().await;
        if trial {
            self.sync_after_entitlement_change(false).await;
        } else if for_checkout {
            let purchase = {
                let mut st = self.lock();
                if st.tasks.card_gen != generation {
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

    pub(crate) async fn abort_and_fail_card(
        &self,
        generation: u64,
        session_id: i64,
        failure: PayCardFailure,
    ) {
        self.abort_and_fail_card_cause(generation, session_id, failure, failure.cancel_reason())
            .await;
    }

    pub(crate) async fn abort_and_fail_card_cause(
        &self,
        generation: u64,
        session_id: i64,
        failure: PayCardFailure,
        cause: &str,
    ) {
        self.0.runner.close();
        self.fail_card_link(generation, failure);
        let _ = self.0.client.bind_cancel(session_id, Some(cause)).await;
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
