use std::sync::Arc;

use crate::error::{PaySbpFailure, sbp_failure_of_reason};
use crate::link_views::PaySbpLinkPhase;
use crate::sbp_link::apply_qr;
use crate::state::Pay;
use crate::status::trial_outcome;
use crate::wire::BindStepState;

pub const SBP_POLL_MS: u64 = 3_000;
const ERRORS_IN_A_ROW: u32 = 5;

impl Pay {
    pub(crate) fn spawn_sbp_poll(&self, generation: u64, session_id: i64) {
        let weak = Arc::downgrade(&self.0);
        let clock = self.0.clock.clone();
        let handle = self.0.runtime.spawn(async move {
            let mut errors: u32 = 0;
            loop {
                clock.sleep(SBP_POLL_MS).await;
                let client = {
                    let Some(inner) = weak.upgrade() else {
                        return;
                    };
                    let pay = Pay(inner, None);
                    if pay.lock().tasks.sbp_gen != generation {
                        return;
                    }
                    pay.0.client.clone()
                };
                let step = client.bind_step(session_id).await;
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let pay = Pay(inner, None);
                if pay.lock().tasks.sbp_gen != generation {
                    return;
                }
                match step {
                    Ok(step) => {
                        errors = 0;
                        match step.state {
                            BindStepState::Linked => {
                                let outcome =
                                    trial_outcome(step.trial, step.trial_refused.as_deref());
                                pay.finish_sbp_linked(generation, outcome).await;
                                return;
                            }
                            BindStepState::Expired => {
                                {
                                    let mut st = pay.lock();
                                    if st.tasks.sbp_gen != generation {
                                        return;
                                    }
                                    st.tasks.sbp_session_id = None;
                                    st.sbp_link.phase = PaySbpLinkPhase::Expired;
                                }
                                pay.publish_sbp_link();
                                return;
                            }
                            BindStepState::Failed => {
                                let failure = sbp_failure_of_reason(step.reason.as_deref());
                                pay.fail_sbp_link(generation, failure);
                                return;
                            }
                            BindStepState::Pending => {
                                if let Some(qr) = step.qr {
                                    let changed = {
                                        let mut st = pay.lock();
                                        if st.tasks.sbp_gen == generation
                                            && st.sbp_link.qr_uri.as_deref()
                                                != Some(qr.uri.as_str())
                                        {
                                            apply_qr(&mut st.sbp_link, Some(qr));
                                            true
                                        } else {
                                            false
                                        }
                                    };
                                    if changed {
                                        pay.publish_sbp_link();
                                    }
                                }
                            }
                        }
                    }
                    Err(_) => {
                        errors += 1;
                        if errors >= ERRORS_IN_A_ROW {
                            pay.fail_sbp_link(generation, PaySbpFailure::Network);
                            return;
                        }
                    }
                }
            }
        });
        self.lock().tasks.sbp_link = Some(handle.abort_handle());
    }
}
