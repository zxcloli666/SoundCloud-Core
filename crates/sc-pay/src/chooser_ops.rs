use crate::chooser::ChooserState;
use crate::chooser_items::{effective_plans, resolved_plan_id};
use crate::link_views::{PayCardLinkView, PaySbpLinkView};
use crate::shared_types::PayRefBonus;
use crate::state::Pay;
use crate::types::{PayIntent, PayMethodId, PayRecipient, PayStep, PayTierId};
use crate::views::PayOrderView;

impl Pay {
    pub async fn open_page(
        &self,
        intent: Option<PayIntent>,
        plan: Option<String>,
        offer_id: Option<String>,
    ) {
        self.close_page().await;
        let premium = self.0.auth.premium();
        {
            let mut st = self.lock();
            st.chooser = ChooserState::open(intent, plan, offer_id, premium);
            st.moments.page_open = true;
        }
        self.publish_chooser();
        self.publish_moment();
        self.refresh_plans().await;
        if self.0.auth.logged_in() {
            tokio::join!(
                self.refresh_subscription(),
                self.refresh_binds(),
                self.refresh_shared(),
                self.refresh_partner()
            );
            if intent == Some(PayIntent::Invite) {
                self.refresh_referral().await;
            }
        }
    }

    pub async fn close_page(&self) {
        let sessions = {
            let mut st = self.lock();
            st.tasks.stop_all();
            st.tasks.order_gen += 1;
            st.tasks.card_gen += 1;
            st.tasks.sbp_gen += 1;
            st.tasks.confirm_target = None;
            st.tasks.confirm_opened_url = None;
            st.tasks.opened_checkout_url = None;
            st.tasks.script_order_id = None;
            st.tasks.script_fallback_url = None;
            st.tasks.active_order = None;
            st.tasks.shop_paying = false;
            st.tasks.held_card = None;
            st.chooser = ChooserState::default();
            st.moments.page_open = false;
            st.order = PayOrderView::default();
            st.card_link = PayCardLinkView::default();
            st.sbp_link = PaySbpLinkView::default();
            [
                st.tasks.card_session_id.take(),
                st.tasks.sbp_session_id.take(),
            ]
        };
        self.0.runner.close();
        self.publish_chooser();
        self.publish_moment();
        self.publish_order();
        self.publish_card_link();
        self.publish_sbp_link();
        for id in sessions.into_iter().flatten() {
            let _ = self.0.client.bind_cancel(id, Some("closed")).await;
        }
    }

    pub fn set_step(&self, step: PayStep) {
        let (fetch_gifts, fetch_referral, fetch_shared) = {
            let mut st = self.lock();
            if step == PayStep::Trial {
                st.chooser.trial_blocked = None;
            }
            if step == PayStep::Manage {
                st.chooser.continue_until = None;
            }
            st.chooser.step = step;
            let logged = self.0.auth.logged_in();
            (
                logged && step == PayStep::Gifts && !st.growth.gifts_loading,
                logged && step == PayStep::Invite && !st.growth.referral_loading,
                logged && step == PayStep::Plan && !st.shared.loaded && !st.shared.loading,
            )
        };
        self.publish_chooser();
        if fetch_gifts {
            let pay = self.detached();
            self.0.runtime.spawn(async move {
                pay.refresh_gifts().await;
            });
        }
        if fetch_referral {
            let pay = self.detached();
            self.0.runtime.spawn(async move {
                pay.refresh_referral().await;
            });
        }
        if fetch_shared {
            let pay = self.detached();
            self.0.runtime.spawn(async move {
                pay.refresh_shared().await;
            });
        }
    }

    pub async fn go_back(&self) {
        let (step, next) = {
            let st = self.lock();
            let view = crate::chooser::derive_chooser(&st.chooser, &self.chooser_env(&st));
            (st.chooser.step, view.back_step)
        };
        match step {
            PayStep::Card => self.cancel_card_link().await,
            PayStep::Sbp => self.cancel_sbp_link().await,
            PayStep::Pay => self.checkout_cancel().await,
            _ => {
                if let Some(target) = next {
                    self.set_step(target);
                }
            }
        }
    }

    pub fn set_tier(&self, tier: PayTierId) {
        let (need_preview, plan_id) = {
            let mut st = self.lock();
            st.chooser.tier = tier;
            if tier.is_shared() {
                st.chooser.recipient = PayRecipient::SelfPass;
            } else {
                st.chooser.shared_preview = None;
            }
            let env = self.chooser_env(&st);
            let plans = effective_plans(&st.chooser, &env);
            let pid = resolved_plan_id(&st.chooser, &env, &plans);
            (tier.is_shared() && self.0.auth.premium(), pid)
        };
        self.publish_chooser();
        if need_preview && let Some(plan_id) = plan_id {
            let pay = self.detached();
            self.0.runtime.spawn(async move {
                pay.load_shared_preview(tier, &plan_id).await;
            });
        }
    }

    pub fn set_recipient(&self, recipient: PayRecipient) {
        self.lock().chooser.recipient = recipient;
        self.publish_chooser();
    }

    pub fn pick_plan(&self, plan_id: String) {
        let (need_preview, tier) = {
            let mut st = self.lock();
            st.chooser.plan_id = Some(plan_id.clone());
            (
                st.chooser.tier.is_shared() && self.0.auth.premium(),
                st.chooser.tier,
            )
        };
        self.publish_chooser();
        if need_preview {
            let pay = self.detached();
            self.0.runtime.spawn(async move {
                pay.load_shared_preview(tier, &plan_id).await;
            });
        }
    }

    pub fn pick_method(&self, method_id: PayMethodId) {
        self.lock().chooser.method_id = Some(method_id);
        self.publish_chooser();
    }

    pub fn set_renew(&self, renew: bool) {
        self.lock().chooser.renew_pref = Some(renew);
        self.publish_chooser();
    }

    pub fn pick_trial_method(&self, method_id: PayMethodId) {
        self.lock().chooser.trial_method = Some(method_id);
        self.publish_chooser();
    }

    pub fn set_ask_trial(&self, ask: bool) {
        self.lock().chooser.ask_trial = ask;
        self.publish_chooser();
    }

    pub fn set_ref_bonus(&self, bonus: Option<PayRefBonus>) {
        {
            let mut st = self.lock();
            st.chooser.ref_bonus = bonus;
            st.growth.ref_error = None;
        }
        self.publish_chooser();
        self.publish_growth();
    }
}
