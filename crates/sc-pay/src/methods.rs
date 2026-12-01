use crate::types::{PayCurrency, PayMethod, PayMethodId, PayOnceFlow};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteContext<'a> {
    pub plan_id: Option<&'a str>,
    pub gift: bool,
    pub shared: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayRoute<'a> {
    pub method: &'a PayMethod,
    pub recurring: bool,
    pub via_bind: bool,
}

pub fn tile_tag(kind: PayMethodId) -> &'static str {
    match kind {
        PayMethodId::Sbp => "NSPK",
        PayMethodId::CardRu => "3-D SECURE",
        PayMethodId::CardIntl => "USD",
        PayMethodId::Crypto => "ON-CHAIN",
        PayMethodId::CryptoTg => "@CryptoBot",
        PayMethodId::Stars => "★",
    }
}

pub fn ordered_methods(methods: &[PayMethod]) -> Vec<PayMethod> {
    let mut out = Vec::with_capacity(methods.len());
    for id in PayMethodId::ORDER {
        for method in methods {
            if method.id == id {
                out.push(method.clone());
            }
        }
    }
    out
}

pub fn has_once(method: &PayMethod) -> bool {
    method.flow != PayOnceFlow::Charge
}

pub fn renewable(method: &PayMethod, ctx: &RouteContext<'_>) -> bool {
    let Some(plan_id) = ctx.plan_id else {
        return false;
    };
    if ctx.gift || !method.renew_plans.iter().any(|p| p == plan_id) {
        return false;
    }
    !(ctx.shared && method.bind.is_some())
}

pub fn usable(method: &PayMethod, ctx: &RouteContext<'_>) -> bool {
    if ctx.gift && !method.gift {
        return false;
    }
    if ctx.shared && !method.shared {
        return false;
    }
    has_once(method) || method.bind.is_some()
}

pub fn choose_route<'a>(
    method: &'a PayMethod,
    renew_on: Option<bool>,
    ctx: &RouteContext<'_>,
) -> PayRoute<'a> {
    let recurring = renewable(method, ctx) && renew_on.unwrap_or(!has_once(method));
    let via_bind = method.bind.is_some() && (recurring || !has_once(method));
    PayRoute {
        method,
        recurring,
        via_bind,
    }
}

pub fn currency_of(route: Option<&PayRoute<'_>>) -> PayCurrency {
    let Some(route) = route else {
        return PayCurrency::RUB;
    };
    if route.via_bind
        && let Some(bind) = &route.method.bind
    {
        return bind.currency;
    }
    route.method.currency
}
