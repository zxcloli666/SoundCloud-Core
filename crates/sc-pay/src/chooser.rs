use crate::chooser_items::{
    active_offer, back_of, build_plan_items, build_tiers, effective_plans, is_buying, next_renewal,
    resolve_trial_method, resolved_plan_id, trial_amount, trial_currency, trial_terms_for,
};
use crate::error::{PayOrderFailure, PayTrialRefusal};
use crate::format::{charge_amount, price_in};
use crate::methods::{self, RouteContext};
use crate::promo::{PayPromo, PromoPricing};
use crate::shared_types::{
    PayBindState, PayBindView, PayOfferTerms, PayRefBonus, PaySharedPreview,
};
use crate::status::PayTrialOffer;
use crate::types::{
    PayCurrency, PayIntent, PayMethod, PayMethodId, PayPlan, PayPrice, PayRecipient, PaySharedTier,
    PayStep, PayTierId,
};
use crate::views::{PayChooserView, PayMethodOption, PayReceiptView};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseRequest {
    pub plan_id: String,
    pub method: PayMethodId,
    pub recurring: bool,
    pub own: bool,
    pub gift: bool,
    pub tier: PayTierId,
    pub ref_code: Option<String>,
    pub offer_id: Option<String>,
    pub trial: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ChooserState {
    pub step: PayStep,
    pub tier: PayTierId,
    pub recipient: PayRecipient,
    pub plan_id: Option<String>,
    pub method_id: Option<PayMethodId>,
    pub renew_pref: Option<bool>,
    pub ref_bonus: Option<PayRefBonus>,
    pub offer_id: Option<String>,
    pub paying: bool,
    pub pay_error: Option<PayOrderFailure>,
    pub last_purchase: Option<PurchaseRequest>,
    pub trial_method: Option<PayMethodId>,
    pub trial_blocked: Option<PayTrialRefusal>,
    pub ask_trial: bool,
    pub shared_preview: Option<PaySharedPreview>,
    pub continue_until: Option<i64>,
}

impl ChooserState {
    pub fn open(
        intent: Option<PayIntent>,
        plan: Option<String>,
        offer_id: Option<String>,
        premium: bool,
    ) -> Self {
        Self {
            step: first_step(intent, premium),
            tier: PayTierId::Solo,
            recipient: if intent == Some(PayIntent::Gift) {
                PayRecipient::Gift
            } else {
                PayRecipient::SelfPass
            },
            plan_id: plan,
            offer_id,
            ..Self::default()
        }
    }

    pub fn is_gift(&self) -> bool {
        self.recipient == PayRecipient::Gift && self.tier == PayTierId::Solo
    }
}

pub fn first_step(intent: Option<PayIntent>, premium: bool) -> PayStep {
    match intent {
        Some(PayIntent::Invite) => PayStep::Invite,
        Some(PayIntent::Confirm) => PayStep::Manage,
        Some(PayIntent::Trial) if !premium => PayStep::Trial,
        Some(_) => PayStep::Overview,
        None if premium => PayStep::Manage,
        None => PayStep::Overview,
    }
}

pub struct ChooserEnv<'a> {
    pub plans: &'a [PayPlan],
    pub shared: &'a [PaySharedTier],
    pub methods: &'a [PayMethod],
    pub promo: Option<&'a PayPromo>,
    pub binds: &'a [PayBindView],
    pub binds_loaded: bool,
    pub trial: Option<&'a PayTrialOffer>,
    pub offer: Option<&'a PayOfferTerms>,
    pub is_shared_member: bool,
    pub premium: bool,
    pub link_for_checkout: bool,
    pub link_trial: bool,
    pub now_secs: i64,
    pub tz_offset: i32,
}

pub fn derive_chooser(state: &ChooserState, env: &ChooserEnv<'_>) -> PayChooserView {
    let offer = active_offer(state, env);
    let plan_list = effective_plans(state, env);
    let plan_id = resolved_plan_id(state, env, &plan_list);
    let selected_plan = plan_id
        .as_deref()
        .and_then(|id| plan_list.iter().find(|plan| plan.id == id));
    let ctx = RouteContext {
        plan_id: plan_id.as_deref(),
        gift: state.is_gift(),
        shared: state.tier.is_shared(),
    };
    let usable_methods: Vec<&PayMethod> = env
        .methods
        .iter()
        .filter(|m| methods::usable(m, &ctx))
        .filter(|m| !(offer.is_some() && m.id == PayMethodId::Stars))
        .filter(|m| {
            if let Some(o) = offer
                && o.requires_bind
            {
                (m.bind.is_some() || m.renew_offers)
                    && m.renew_plans.iter().any(|p| p == &o.plan_id)
            } else {
                true
            }
        })
        .collect();
    let picked = state
        .method_id
        .and_then(|id| usable_methods.iter().copied().find(|m| m.id == id));
    let forced_renew = offer.is_some_and(|o| o.requires_bind);
    let renew_pref = if forced_renew {
        Some(true)
    } else {
        state.renew_pref
    };
    let route = picked.map(|m| methods::choose_route(m, renew_pref, &ctx));
    let currency = route
        .as_ref()
        .map(|r| methods::currency_of(Some(r)))
        .or_else(|| offer.map(|o| o.currency))
        .unwrap_or(PayCurrency::RUB);
    let recurring = route.as_ref().is_some_and(|r| r.recurring);
    let via_bind = route
        .as_ref()
        .is_some_and(|r| r.via_bind && r.method.bind.is_some());
    let bind_state = if via_bind {
        picked.and_then(|m| {
            env.binds_loaded.then(|| {
                env.binds
                    .iter()
                    .find(|b| b.method == m.id)
                    .map_or(PayBindState::None, |b| b.state)
            })
        })
    } else {
        None
    };
    let needs_link = via_bind && bind_state != Some(PayBindState::Linked);
    let can_once = picked.is_some_and(methods::has_once) && !forced_renew;
    let renew_available = picked.is_some_and(|m| methods::renewable(m, &ctx)) && !forced_renew;
    let period_days = picked
        .and_then(|m| m.period_days)
        .or_else(|| selected_plan.map(|p| p.period_days))
        .unwrap_or(30);
    let can_pay = !env.is_shared_member
        && picked.is_some()
        && plan_id.is_some()
        && !state.paying
        && !(via_bind && bind_state.is_none());

    let pricing = PromoPricing {
        promo: env.promo,
        offer,
        is_gift: state.is_gift(),
        is_shared: state.tier.is_shared(),
        picked,
        renew_pref,
    };
    let plans = build_plan_items(&plan_list, plan_id.as_deref(), currency, &pricing);
    let selected_item = plans.iter().find(|item| item.selected);
    let amount_text = selected_item
        .map(|item| item.price_text.clone())
        .unwrap_or_default();
    let tiers = build_tiers(state.tier, plan_id.as_deref(), currency, &pricing, env);
    let method_options = usable_methods
        .iter()
        .map(|m| PayMethodOption {
            id: m.id,
            tag: m.tag,
            badge_tag: methods::tile_tag(m.id).to_string(),
            currency: m.currency,
            flow: m.flow,
            bind_flow: m.bind.as_ref().map(|b| b.flow),
            selected: picked.is_some_and(|p| p.id == m.id),
        })
        .collect();
    let trial_method = resolve_trial_method(state.trial_method, env.trial);
    let trial_terms = trial_terms_for(trial_method, env.trial);
    let trial_mode = trial_terms.map(|t| t.mode);
    let trial_days = trial_terms
        .map(|t| t.days)
        .or_else(|| env.trial.map(|t| t.days))
        .unwrap_or(0);
    let trial_initial_minor = trial_terms.map_or(0, |t| t.initial_amount_minor);
    let trial_amount_text = trial_amount(trial_method, env);
    let trial_zero_text = charge_amount(trial_initial_minor, trial_currency(trial_method, env));
    let trial_next_at = env
        .trial
        .filter(|t| t.available && trial_days > 0)
        .map(|_| next_renewal(env.now_secs, trial_days, env.tz_offset));
    let trial_blocked = state
        .trial_blocked
        .or_else(|| env.trial.filter(|t| !t.available).and_then(|t| t.reason));
    let buying = is_buying(state.step, env.link_for_checkout, env.link_trial);
    let back_step = back_of(
        state.step,
        env.premium,
        env.link_for_checkout,
        env.link_trial,
    );
    let ref_days = if let Some(bonus) = &state.ref_bonus
        && !state.is_gift()
        && offer.is_none()
    {
        bonus.days
    } else {
        0
    };
    let receipt = PayReceiptView {
        tier: state.tier,
        is_gift: state.is_gift(),
        months: selected_plan.map_or(0, |p| p.months),
        method: picked.map(|m| m.id),
        recurring,
        next_renew_at: recurring.then(|| next_renewal(env.now_secs, period_days, env.tz_offset)),
        ref_days,
        amount_text: amount_text.clone(),
        list_amount_text: selected_item.and_then(|item| item.list_price_text.clone()),
        promo_discount_pct: selected_item.map_or(0, |item| item.promo_discount_pct),
        bonus_tag: selected_item.and_then(|item| item.bonus_tag.clone()),
        currency,
    };
    let promo = if offer.is_none() {
        env.promo
            .filter(|p| !state.is_gift() || p.applies_to_gifts)
            .cloned()
    } else {
        None
    };

    let format_offer_price = |price: &PayPrice| {
        let (amount, shown) = price_in(price, currency);
        charge_amount(amount, shown)
    };
    let offer_second_text = offer
        .and_then(|o| o.second_price.as_ref())
        .map(format_offer_price);
    let offer_renews_text = offer
        .and_then(|o| o.renews_at_price.as_ref())
        .map(format_offer_price);

    PayChooserView {
        step: state.step,
        tier: state.tier,
        recipient: state.recipient,
        plan_id,
        method_id: picked.map(|m| m.id),
        renew_pref: state.renew_pref,
        ref_bonus: state.ref_bonus.clone(),
        offer_id: offer.map(|o| o.id.clone()),
        plans,
        tiers,
        methods: method_options,
        currency,
        amount_text,
        recurring,
        via_bind,
        bind_state,
        needs_link,
        can_once,
        renew_available,
        period_days,
        shared_preview: state
            .tier
            .is_shared()
            .then(|| state.shared_preview.clone())
            .flatten(),
        can_pay,
        paying: state.paying,
        pay_error: state.pay_error,
        trial_method,
        trial_mode,
        trial_days,
        trial_initial_minor,
        trial_amount_text,
        trial_zero_text,
        trial_next_at,
        trial_blocked,
        ask_trial: state.ask_trial,
        buying,
        back_step,
        offer_second_text,
        offer_renews_text,
        offer_grant_days: offer.map_or(0, |o| o.grant_days),
        continue_until: state.continue_until,
        promo,
        receipt,
    }
}

pub fn purchase_now(state: &ChooserState, env: &ChooserEnv<'_>) -> Option<PurchaseRequest> {
    let view = derive_chooser(state, env);
    let plan_id = view.plan_id?;
    let method = view.method_id?;
    let gift = state.is_gift();
    let ref_code = if !gift && view.offer_id.is_none() {
        state.ref_bonus.as_ref().map(|b| b.code.clone())
    } else {
        None
    };
    Some(PurchaseRequest {
        plan_id,
        method,
        recurring: view.recurring,
        own: true,
        gift,
        tier: state.tier,
        ref_code,
        offer_id: view.offer_id,
        trial: false,
    })
}
