use std::sync::{Arc, Weak};

use crate::error::{ClientError, PayCardFailure, card_failure_of_reason};
use crate::link_views::{PayCardLinkPhase, PayCardWorkerPhase};
use crate::state::{Inner, Pay, stop};
use crate::status::{PayTrialOutcome, trial_outcome};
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
    pub(crate) async fn follow_card_bind_weak(
        weak: Weak<Inner>,
        generation: u64,
        session_id: i64,
        first: Option<BindStepPayload>,
        initial_page: Option<String>,
    ) {
        let (clock, client, runner) = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            (
                inner.clock.clone(),
                inner.client.clone(),
                inner.runner.clone(),
            )
        };
        let (page_tx, mut page_rx) = tokio::sync::mpsc::unbounded_channel::<PageVisit>();
        let mut page_state = PageState::None;
        let mut step = first;
        let mut until = clock.now_ms() + CARD_LINK_WAIT_MS;
        let mut errors: u32 = 0;

        if let Some(url) = initial_page {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let pay = Pay(inner, None);
            page_state = PageState::Open;
            until = clock.now_ms() + CARD_PAGE_WAIT_MS;
            pay.set_card_worker_phase(generation, PayCardWorkerPhase::Confirm);
            pay.spawn_card_page(generation, url, page_tx.clone());
        }

        loop {
            enum Action {
                Continue,
                Linked(Option<PayTrialOutcome>),
                Fail(PayCardFailure, Option<String>),
            }
            let action = {
                let Some(inner) = weak.upgrade() else {
                    runner.abort();
                    return;
                };
                let pay = Pay(inner, None);
                if pay.lock().tasks.card_gen != generation {
                    runner.abort();
                    return;
                }
                while let Ok(visit) = page_rx.try_recv() {
                    match visit {
                        PageVisit::Refused | PageVisit::Failed => page_state = PageState::Failed,
                        PageVisit::Result(_) => {
                            page_state = PageState::Done;
                            until = clock.now_ms() + CARD_LINK_WAIT_MS;
                            pay.set_card_worker_phase(generation, PayCardWorkerPhase::Linking);
                        }
                        PageVisit::Closed | PageVisit::Aborted => {
                            page_state = PageState::Closed(clock.now_ms());
                            until = clock.now_ms() + CARD_LINK_WAIT_MS;
                            pay.set_card_worker_phase(generation, PayCardWorkerPhase::Linking);
                        }
                    }
                }
                let mut next = Action::Continue;
                if let Some(current) = &step {
                    match current.state {
                        BindStepState::Linked => {
                            let outcome = trial_outcome(
                                current.trial.clone(),
                                current.trial_refused.as_deref(),
                            );
                            next = Action::Linked(outcome);
                        }
                        BindStepState::Expired => {
                            next = Action::Fail(PayCardFailure::Timeout, None);
                        }
                        BindStepState::Failed => {
                            let raw = current.reason.as_deref().unwrap_or_default().to_owned();
                            let failure = card_failure_of_reason(&raw);
                            next = Action::Fail(failure, Some(raw));
                        }
                        BindStepState::Pending => {
                            if let Some(url) = &current.page_url
                                && page_state == PageState::None
                            {
                                page_state = PageState::Open;
                                until = clock.now_ms() + CARD_PAGE_WAIT_MS;
                                pay.set_card_worker_phase(generation, PayCardWorkerPhase::Confirm);
                                pay.spawn_card_page(generation, url.clone(), page_tx.clone());
                            } else if page_state == PageState::None {
                                pay.set_card_worker_phase(generation, PayCardWorkerPhase::Checking);
                            }
                        }
                    }
                }
                if matches!(next, Action::Continue) {
                    if page_state == PageState::Failed {
                        next = Action::Fail(PayCardFailure::Page, None);
                    } else if let PageState::Closed(at) = page_state
                        && clock.now_ms().saturating_sub(at) > CARD_CLOSED_GRACE_MS
                    {
                        next = Action::Fail(PayCardFailure::Closed, None);
                    } else if clock.now_ms() > until {
                        next = Action::Fail(PayCardFailure::Timeout, None);
                    }
                }
                next
            };
            match action {
                Action::Continue => {}
                Action::Linked(outcome) => {
                    Pay::finish_card_linked_weak(weak, generation, outcome).await;
                    return;
                }
                Action::Fail(failure, cause) => {
                    runner.close();
                    if let Some(inner) = weak.upgrade() {
                        Pay(inner, None).fail_card_link(generation, failure);
                    }
                    let reason = cause.as_deref().unwrap_or_else(|| failure.cancel_reason());
                    let _ = client.bind_cancel(session_id, Some(reason)).await;
                    return;
                }
            }
            clock.sleep(CARD_POLL_MS).await;
            let active = weak
                .upgrade()
                .is_some_and(|inner| Pay(inner, None).lock().tasks.card_gen == generation);
            if !active {
                runner.abort();
                return;
            }
            match client.bind_step(session_id).await {
                Ok(next) => {
                    step = Some(next);
                    errors = 0;
                }
                Err(ClientError::Status { status: 409, .. }) => {
                    runner.close();
                    if let Some(inner) = weak.upgrade() {
                        Pay(inner, None).fail_card_link(generation, PayCardFailure::Busy);
                    }
                    let _ = client
                        .bind_cancel(session_id, Some(PayCardFailure::Busy.cancel_reason()))
                        .await;
                    return;
                }
                Err(_) => {
                    errors += 1;
                    if errors >= ERRORS_IN_A_ROW {
                        runner.close();
                        if let Some(inner) = weak.upgrade() {
                            Pay(inner, None).fail_card_link(generation, PayCardFailure::Network);
                        }
                        let _ = client
                            .bind_cancel(session_id, Some(PayCardFailure::Network.cancel_reason()))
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
        let weak = Arc::downgrade(&self.0);
        let runner = self.0.runner.clone();
        let handle = self.0.runtime.spawn(async move {
            let active = weak
                .upgrade()
                .is_some_and(|inner| Pay(inner, None).lock().tasks.card_gen == generation);
            if !active {
                return;
            }
            let visit = runner.page(&url).await.unwrap_or(PageVisit::Failed);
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
}
