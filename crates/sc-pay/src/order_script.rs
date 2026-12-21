use std::sync::Arc;

use sc_pay_card::{Bundle, Flow, OpenAlt, Outcome, acceptable_page};
use serde_json::Value;

use crate::format::qr_matrix;
use crate::order_poll::QR_REFRESH_CAP;
use crate::state::{Pay, stop};
use crate::types::{PayAltKind, PayAltLink};
use crate::views::{PayOrderActionView, PayOrderPhase};

const DEFAULT_SCRIPT_POLL_MS: u64 = 3_000;

struct ScriptStep {
    keep_polling: bool,
    poll_ms: u64,
    check_order_now: bool,
}

impl Pay {
    pub(crate) fn launch_order_script(
        &self,
        generation: u64,
        order_id: String,
        bundle: Bundle,
        params: Value,
    ) {
        let fallback_url = params
            .get("payment_url")
            .and_then(Value::as_str)
            .filter(|url| acceptable_page(url))
            .map(String::from);
        {
            let mut st = self.lock();
            if st.tasks.order_gen != generation {
                return;
            }
            stop(&mut st.tasks.order_script);
            st.tasks.script_fallback_url = fallback_url;
        }
        self.0.runner.abort();
        let weak = Arc::downgrade(&self.0);
        let runner = self.0.runner.clone();
        let clock = self.0.clock.clone();
        let env = self.card_env();
        let handle = self.0.runtime.spawn(async move {
            let opened = runner.open(bundle, params, env).await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let pay = Pay(inner, None);
            if pay.lock().tasks.order_gen != generation {
                return;
            }
            if !matches!(opened, Ok(Flow::Order)) {
                pay.fallback_order_script(generation);
                return;
            }
            let first = match runner.call("start").await {
                Ok(outcome) => outcome,
                Err(_) => {
                    pay.fallback_order_script(generation);
                    return;
                }
            };
            let mut step = pay.apply_script_outcome(generation, first, true);
            if step.check_order_now {
                pay.check_order_once(generation, &order_id).await;
            }
            drop(pay);
            if !step.keep_polling {
                return;
            }
            loop {
                clock.sleep(step.poll_ms).await;
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let pay = Pay(inner, None);
                if pay.lock().tasks.order_gen != generation {
                    return;
                }
                drop(pay);
                let next = match runner.call("poll").await {
                    Ok(outcome) => outcome,
                    Err(_) => return,
                };
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let pay = Pay(inner, None);
                if pay.lock().tasks.order_gen != generation {
                    return;
                }
                step = pay.apply_script_outcome(generation, next, false);
                if step.check_order_now {
                    pay.check_order_once(generation, &order_id).await;
                }
                if !step.keep_polling {
                    return;
                }
            }
        });
        let mut st = self.lock();
        if st.tasks.order_gen == generation {
            st.tasks.order_script = Some(handle.abort_handle());
        } else {
            handle.abort();
        }
    }

    pub async fn refresh_order_qr(&self) {
        let (generation, order_id, qr_refreshes, has_script, is_qr) = {
            let st = self.lock();
            (
                st.tasks.order_gen,
                st.tasks.script_order_id.clone(),
                st.order.qr_refreshes,
                st.tasks.script_order_id.is_some(),
                matches!(st.order.action, Some(PayOrderActionView::Qr { .. })),
            )
        };
        if has_script && let Some(order_id) = order_id {
            if let Ok(outcome) = self.0.runner.call("refresh").await {
                let step = self.apply_script_outcome(generation, outcome, false);
                if step.check_order_now {
                    self.check_order_once(generation, &order_id).await;
                }
            }
            return;
        }
        if is_qr && qr_refreshes < QR_REFRESH_CAP {
            self.refresh_qr(generation, qr_refreshes).await;
        }
    }

    fn apply_script_outcome(
        &self,
        generation: u64,
        outcome: Outcome,
        allow_fallback: bool,
    ) -> ScriptStep {
        let mut auto_open: Option<String> = None;
        let step = {
            let mut st = self.lock();
            if st.tasks.order_gen != generation {
                return ScriptStep {
                    keep_polling: false,
                    poll_ms: DEFAULT_SCRIPT_POLL_MS,
                    check_order_now: false,
                };
            }
            match outcome {
                Outcome::Qr {
                    qr,
                    url,
                    expires_in,
                    can_refresh,
                    poll_ms,
                } => {
                    let matrix = qr_matrix(&qr);
                    let expires_at = expires_in.map(|s| self.0.clock.now_secs() + s as i64);
                    st.order.phase = PayOrderPhase::Waiting;
                    st.order.action = Some(PayOrderActionView::Qr {
                        payload: qr,
                        matrix,
                        url: url.filter(|link| acceptable_page(link)),
                        can_refresh: can_refresh.unwrap_or(false),
                        expires_at,
                    });
                    ScriptStep {
                        keep_polling: true,
                        poll_ms: poll_ms.unwrap_or(DEFAULT_SCRIPT_POLL_MS),
                        check_order_now: false,
                    }
                }
                Outcome::Open { url, alt } if acceptable_page(&url) => {
                    let alt = map_alts(alt);
                    if st.tasks.opened_checkout_url.as_deref() != Some(url.as_str()) {
                        st.tasks.opened_checkout_url = Some(url.clone());
                        auto_open = Some(url.clone());
                    }
                    st.order.phase = PayOrderPhase::Waiting;
                    st.order.action = Some(PayOrderActionView::Open { url, alt });
                    ScriptStep {
                        keep_polling: false,
                        poll_ms: DEFAULT_SCRIPT_POLL_MS,
                        check_order_now: false,
                    }
                }
                Outcome::Pending { .. } => ScriptStep {
                    keep_polling: true,
                    poll_ms: DEFAULT_SCRIPT_POLL_MS,
                    check_order_now: false,
                },
                Outcome::Succeeded { .. } => ScriptStep {
                    keep_polling: false,
                    poll_ms: DEFAULT_SCRIPT_POLL_MS,
                    check_order_now: true,
                },
                Outcome::Failed { reason } => {
                    let terminal_hint =
                        matches!(reason.as_str(), "expired" | "declined" | "blocked");
                    if !terminal_hint
                        && allow_fallback
                        && let Some(url) = st.tasks.script_fallback_url.clone()
                    {
                        if st.tasks.opened_checkout_url.as_deref() != Some(url.as_str()) {
                            st.tasks.opened_checkout_url = Some(url.clone());
                            auto_open = Some(url.clone());
                        }
                        st.order.phase = PayOrderPhase::Waiting;
                        st.order.action = Some(PayOrderActionView::Open {
                            url,
                            alt: Vec::new(),
                        });
                        ScriptStep {
                            keep_polling: false,
                            poll_ms: DEFAULT_SCRIPT_POLL_MS,
                            check_order_now: false,
                        }
                    } else {
                        ScriptStep {
                            keep_polling: false,
                            poll_ms: DEFAULT_SCRIPT_POLL_MS,
                            check_order_now: true,
                        }
                    }
                }
                Outcome::Open { .. }
                | Outcome::Invalid { .. }
                | Outcome::Page { .. }
                | Outcome::Token { .. } => {
                    if allow_fallback && let Some(url) = st.tasks.script_fallback_url.clone() {
                        if st.tasks.opened_checkout_url.as_deref() != Some(url.as_str()) {
                            st.tasks.opened_checkout_url = Some(url.clone());
                            auto_open = Some(url.clone());
                        }
                        st.order.phase = PayOrderPhase::Waiting;
                        st.order.action = Some(PayOrderActionView::Open {
                            url,
                            alt: Vec::new(),
                        });
                    }
                    ScriptStep {
                        keep_polling: false,
                        poll_ms: DEFAULT_SCRIPT_POLL_MS,
                        check_order_now: false,
                    }
                }
            }
        };
        self.publish_order();
        if let Some(url) = auto_open {
            let _ = self.0.opener.open_url(&url);
        }
        step
    }

    fn fallback_order_script(&self, generation: u64) {
        let auto_open = {
            let mut st = self.lock();
            if st.tasks.order_gen != generation {
                return;
            }
            let Some(url) = st.tasks.script_fallback_url.clone() else {
                return;
            };
            let open = if st.tasks.opened_checkout_url.as_deref() != Some(url.as_str()) {
                st.tasks.opened_checkout_url = Some(url.clone());
                Some(url.clone())
            } else {
                None
            };
            st.order.phase = PayOrderPhase::Waiting;
            st.order.action = Some(PayOrderActionView::Open {
                url,
                alt: Vec::new(),
            });
            open
        };
        self.publish_order();
        if let Some(url) = auto_open {
            let _ = self.0.opener.open_url(&url);
        }
    }

    async fn check_order_once(&self, generation: u64, order_id: &str) {
        let is_shop = {
            let st = self.lock();
            if st.tasks.order_gen != generation {
                return;
            }
            st.tasks.is_shop()
        };
        let Ok(order) = self.0.client.order_for(is_shop, order_id).await else {
            return;
        };
        let qr_refreshes = {
            let st = self.lock();
            if st.tasks.order_gen != generation {
                return;
            }
            st.order.qr_refreshes
        };
        if self.apply_order(generation, order.clone(), qr_refreshes, false) {
            self.handle_terminal_order(generation, &order, false, qr_refreshes, is_shop)
                .await;
        }
    }
}

fn map_alts(alt: Vec<OpenAlt>) -> Vec<PayAltLink> {
    alt.into_iter()
        .filter(|a| acceptable_page(&a.url))
        .filter_map(|a| {
            let kind = match a.kind.as_str() {
                "app" => PayAltKind::App,
                "web" => PayAltKind::Web,
                "mini" => PayAltKind::Mini,
                _ => return None,
            };
            Some(PayAltLink { kind, url: a.url })
        })
        .collect()
}
