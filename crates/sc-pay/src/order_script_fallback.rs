use crate::state::{Pay, stop};
use crate::views::PayOrderPhase;
use crate::wire::{OrderActionPayload, OrderPayload};

fn push_unique(tried: &mut Vec<String>, step: Option<String>) {
    if let Some(s) = step.filter(|v| !v.trim().is_empty())
        && !tried.iter().any(|existing| existing == &s)
    {
        tried.push(s);
    }
}

impl Pay {
    pub(crate) async fn try_script_fallback(&self, generation: u64, order_id: &str) {
        let (tried, old_expires_at, qr_refreshes, is_shop) = {
            let mut st = self.lock();
            if st.tasks.order_gen != generation {
                return;
            }
            stop(&mut st.tasks.order_poll);
            let step = st
                .tasks
                .current_step
                .clone()
                .or_else(|| Some("cispay:script".to_string()));
            push_unique(&mut st.tasks.tried_steps, step);
            let tried = st.tasks.tried_steps.clone();
            let old_expires_at = st.order.order.as_ref().and_then(|o| o.expires_at);
            let qr_refreshes = st.order.qr_refreshes;
            let is_shop = st.tasks.is_shop();
            st.tasks.fallback_in_flight = true;
            st.order.fallback_loading = true;
            (tried, old_expires_at, qr_refreshes, is_shop)
        };

        let result = self.0.client.fallback_order(order_id, &tried).await;
        if let Ok(fallback_order) = result
            && matches!(
                fallback_order.action,
                Some(OrderActionPayload::Qr { .. } | OrderActionPayload::Open { .. })
            )
        {
            self.apply_fallback_payload(generation, fallback_order, qr_refreshes, is_shop)
                .await;
            return;
        }

        let should_repoll = {
            let mut st = self.lock();
            if st.tasks.order_gen != generation {
                return;
            }
            st.tasks.fallback_in_flight = false;
            st.tasks.fallback_override_order_id = Some(order_id.to_string());
            st.order.fallback_loading = false;
            st.order.fallback_available = false;
            true
        };
        self.fallback_order_script(generation);
        if should_repoll {
            self.spawn_order_poll(
                generation,
                order_id.to_string(),
                old_expires_at,
                false,
                qr_refreshes,
                is_shop,
            );
        }
    }

    pub async fn fallback_order(&self) {
        let Some((generation, order_id, tried, old_expires_at, qr_refreshes, is_shop, was_script)) =
            ({
                let mut st = self.lock();
                if st.tasks.fallback_in_flight
                    || !st.order.fallback_available
                    || st.order.phase != PayOrderPhase::Waiting
                {
                    None
                } else if let Some(active) = st.order.order.clone() {
                    let generation = st.tasks.order_gen;
                    let was_script = st.tasks.script_order_id.is_some();
                    let step = st
                        .tasks
                        .current_step
                        .clone()
                        .or_else(|| was_script.then(|| "cispay:script".to_string()));
                    push_unique(&mut st.tasks.tried_steps, step);
                    let tried = st.tasks.tried_steps.clone();
                    let qr_refreshes = st.order.qr_refreshes;
                    let is_shop = st.tasks.is_shop() || active.product_kind.is_some();
                    stop(&mut st.tasks.order_poll);
                    stop(&mut st.tasks.order_script);
                    st.tasks.fallback_in_flight = true;
                    st.order.fallback_loading = true;
                    Some((
                        generation,
                        active.order_id,
                        tried,
                        active.expires_at,
                        qr_refreshes,
                        is_shop,
                        was_script,
                    ))
                } else {
                    None
                }
            })
        else {
            return;
        };

        self.0.runner.abort();
        self.publish_order();

        let result = self.0.client.fallback_order(&order_id, &tried).await;
        if let Ok(fallback_order) = result {
            self.apply_fallback_payload(generation, fallback_order, qr_refreshes, is_shop)
                .await;
            return;
        }

        let has_saved_url = {
            let mut st = self.lock();
            if st.tasks.order_gen != generation {
                return;
            }
            st.tasks.fallback_in_flight = false;
            st.tasks.fallback_override_order_id = Some(order_id.clone());
            st.order.fallback_loading = false;
            st.order.fallback_available = false;
            was_script && st.tasks.script_fallback_url.is_some()
        };
        if has_saved_url {
            self.fallback_order_script(generation);
        } else {
            self.publish_order();
        }
        self.spawn_order_poll(
            generation,
            order_id,
            old_expires_at,
            false,
            qr_refreshes,
            is_shop,
        );
    }

    async fn apply_fallback_payload(
        &self,
        generation: u64,
        fallback_order: OrderPayload,
        qr_refreshes: u8,
        is_shop: bool,
    ) {
        let first_is_qr = matches!(fallback_order.action, Some(OrderActionPayload::Qr { .. }));
        {
            let mut st = self.lock();
            if st.tasks.order_gen != generation {
                return;
            }
            stop(&mut st.tasks.order_poll);
            stop(&mut st.tasks.order_script);
            st.tasks.script_order_id = None;
            st.tasks.script_fallback_url = None;
            st.tasks.fallback_in_flight = false;
            st.tasks.fallback_override_order_id = None;
            st.tasks.current_step = fallback_order.step.clone();
            if matches!(fallback_order.action, Some(OrderActionPayload::Open { .. })) {
                st.tasks.opened_checkout_url = None;
            }
        }
        self.0.runner.close();

        let next_id = fallback_order.order_id.clone();
        let next_exp = fallback_order.expires_at;
        let next_shop = is_shop || fallback_order.product_kind.is_some();
        let terminal = self.apply_order(
            generation,
            fallback_order.clone(),
            qr_refreshes,
            first_is_qr,
        );
        if terminal {
            self.handle_terminal_order(
                generation,
                &fallback_order,
                first_is_qr,
                qr_refreshes,
                next_shop,
            )
            .await;
            return;
        }
        {
            let mut st = self.lock();
            if st.tasks.order_gen != generation {
                return;
            }
            st.tasks.fallback_override_order_id = Some(next_id.clone());
        }
        self.spawn_order_poll(
            generation,
            next_id,
            next_exp,
            first_is_qr,
            qr_refreshes,
            next_shop,
        );
    }
}
