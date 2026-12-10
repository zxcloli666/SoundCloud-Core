use sc_api::testing::Reply;
use sc_pay_card::{Bundle, Flow};
use serde_json::{Value, json};

use super::{START_SECS, sign_bundle};

pub fn plans_payload() -> Value {
    json!({
        "api": 2,
        "plans": [
            { "id": "m1", "months": 1, "period_days": 30, "savings_pct": 0, "price": { "RUB": 299, "USD": 399, "XTR": 199 } },
            { "id": "m3", "months": 3, "period_days": 90, "savings_pct": 15, "price": { "RUB": 749, "USD": 999, "XTR": 499 } },
            { "id": "m12", "months": 12, "period_days": 365, "savings_pct": 33, "price": { "RUB": 2390, "USD": 3190, "XTR": 1590 } }
        ],
        "shared": [
            {
                "tier": "duo",
                "seats": 1,
                "plans": [
                    { "id": "m1", "months": 1, "period_days": 30, "savings_pct": 0, "price": { "RUB": 449, "USD": 599, "XTR": 299 } },
                    { "id": "m12", "months": 12, "period_days": 365, "savings_pct": 30, "price": { "RUB": 3690, "USD": 4990, "XTR": 2490 } }
                ]
            },
            {
                "tier": "family",
                "seats": 3,
                "plans": [
                    { "id": "m1", "months": 1, "period_days": 30, "savings_pct": 0, "price": { "RUB": 699, "USD": 899, "XTR": 499 } }
                ]
            }
        ],
        "methods": [
            {
                "id": "sbp",
                "tag": "ru",
                "currency": "RUB",
                "flow": "qr",
                "renew_plans": ["m1", "m3", "m12"],
                "period_days": null,
                "gift": true,
                "shared": true,
                "bind": { "flow": "qr", "currency": "RUB" }
            },
            {
                "id": "card_ru",
                "tag": "ru",
                "currency": "RUB",
                "flow": "open",
                "renew_plans": ["m1", "m3", "m12"],
                "period_days": null,
                "gift": true,
                "shared": true,
                "bind": { "flow": "card_form", "currency": "RUB" }
            },
            {
                "id": "card_intl",
                "tag": "world",
                "currency": "USD",
                "flow": "charge",
                "renew_plans": ["m1", "m12"],
                "period_days": null,
                "gift": false,
                "shared": false,
                "bind": { "flow": "card_form", "currency": "USD" }
            },
            {
                "id": "crypto_tg",
                "tag": "world",
                "currency": "USD",
                "flow": "open",
                "renew_plans": [],
                "period_days": null,
                "gift": true,
                "shared": true,
                "bind": null
            },
            {
                "id": "stars",
                "tag": "world",
                "currency": "XTR",
                "flow": "open",
                "renew_plans": [],
                "period_days": null,
                "gift": true,
                "shared": false,
                "bind": null
            }
        ]
    })
}

pub fn subscription_payload(premium: bool, renewal: Value, trial: Value) -> Value {
    json!({
        "api": 2,
        "premium": premium,
        "premium_until": if premium { START_SECS + 30 * 86_400 } else { 0 },
        "star_since": if premium { Value::from(START_SECS - 86_400) } else { Value::Null },
        "last_ended_at": Value::Null,
        "sources": if premium {
            json!([{ "category": "paid", "ends_at": START_SECS + 30 * 86_400, "renews": !renewal.is_null() }])
        } else {
            json!([])
        },
        "renewal": renewal,
        "trial": trial,
        "discord": Value::Null
    })
}

pub fn trial_available() -> Value {
    json!({
        "available": true,
        "days": 7,
        "methods": ["sbp", "card_ru", "card_intl"],
        "reason": null,
        "active": null
    })
}

pub fn trial_grant() -> Value {
    json!({
        "ends_at": START_SECS + 7 * 86_400,
        "charge_at": START_SECS + 7 * 86_400,
        "amount_minor": 299,
        "currency": "RUB"
    })
}

pub fn binds_payload(card_state: &str, sbp_state: &str) -> Value {
    json!({
        "api": 2,
        "methods": [
            { "method": "sbp", "state": sbp_state, "can_link": true, "flow": "qr" },
            { "method": "card_ru", "state": card_state, "can_link": true, "flow": "card_form" },
            { "method": "card_intl", "state": "none", "can_link": true, "flow": "card_form" }
        ],
        "trial": trial_available()
    })
}

pub fn shared_none_payload() -> Value {
    json!({ "role": "none", "owner": null, "member_of": null })
}

pub fn order_payload(
    order_id: &str,
    status: &str,
    method: &str,
    action: Value,
    reason: Option<&str>,
) -> Value {
    json!({
        "api": 2,
        "order_id": order_id,
        "status": status,
        "reason": reason,
        "method": method,
        "plan_id": "m1",
        "tier": "solo",
        "amount_minor": 299,
        "currency": "RUB",
        "recurring": false,
        "gift": false,
        "gift_code": null,
        "expires_at": START_SECS + 300,
        "paid_at": if status == "granted" { Value::from(START_SECS + 5) } else { Value::Null },
        "granted_at": if status == "granted" { Value::from(START_SECS + 6) } else { Value::Null },
        "premium_until": if status == "granted" { START_SECS + 30 * 86_400 } else { 0 },
        "action": action
    })
}

pub fn confirm_bundle() -> Bundle {
    sign_bundle(
        "confirm_test",
        Flow::Confirm,
        &["acq.test"],
        &["acq.test", "pay.scnative.dev"],
        r#"
        if inputs.action == "navigate" then
            if string.find(tostring(inputs.url or ""), "pay.scnative.dev/done", 1, true) then
                return { state = "pending" }
            end
            return { state = "page" }
        end
        return { state = "pending" }
        "#,
    )
}

pub fn page_card_bundle() -> Bundle {
    sign_bundle(
        "card_page_test",
        Flow::CardForm,
        &["acq.test"],
        &["acq.test", "pay.scnative.dev"],
        r#"
        if inputs.action == "submit" then
            local r = http({
                method = "POST",
                url = "https://acq.test/init",
                headers = { ["content-type"] = "application/json" },
                body = json_encode({ bin = string.sub(inputs.card.number, 1, 6), session = inputs.params.sid })
            })
            if r.status ~= 200 then
                return { state = "failed", reason = "declined" }
            end
            return { state = "page", page_url = "https://acq.test/3ds?sid=" .. tostring(inputs.params.sid) }
        end
        if inputs.action == "navigate" then
            if string.find(tostring(inputs.url or ""), "pay.scnative.dev/bind-ok", 1, true) then
                return { state = "succeeded" }
            end
            return { state = "page" }
        end
        return { state = "pending" }
        "#,
    )
}

pub fn token_card_bundle() -> Bundle {
    sign_bundle(
        "card_tok_test",
        Flow::CardForm,
        &["acq.test"],
        &["acq.test"],
        r#"
        if inputs.action == "submit" then
            local r = http({
                method = "POST",
                url = "https://acq.test/tokenize",
                headers = { ["content-type"] = "application/json" },
                body = json_encode({ last4 = string.sub(inputs.card.number, -4) })
            })
            if r.status ~= 200 then
                return { state = "failed", reason = "rejected" }
            end
            return { state = "token", token = "yuno-tok-123" }
        end
        return { state = "pending" }
        "#,
    )
}

pub fn standard(path: &str) -> Option<Reply> {
    let body = match path {
        "/api/plans" => plans_payload(),
        "/api/me/subscription" => subscription_payload(false, Value::Null, trial_available()),
        "/api/binds" => binds_payload("none", "none"),
        "/api/shared" => shared_none_payload(),
        _ => return None,
    };
    Some(Reply::json(200, &body.to_string()))
}

pub fn open_order(order_id: &str, url: &str, alt: Value) -> Value {
    order_payload(
        order_id,
        "pending",
        "crypto_tg",
        json!({ "type": "open", "url": url, "alt": alt }),
        None,
    )
}

pub fn card_start_reply(session: i64, method: &str, bundle: &Bundle) -> Reply {
    Reply::json(
        200,
        &json!({
            "api": 2,
            "state": "open",
            "session_id": session,
            "method": method,
            "flow": "card_form",
            "expires_at": START_SECS + 600,
            "runner": { "bundle": bundle, "params": {} }
        })
        .to_string(),
    )
}

pub fn not_found() -> Reply {
    Reply::json(404, r#"{"message":"not_found"}"#)
}

pub fn env_card_bundle() -> Bundle {
    sign_bundle(
        "card_env_test",
        Flow::CardForm,
        &["acq.test"],
        &["acq.test"],
        r#"
        if inputs.action == "submit" then
            http({
                method = "POST",
                url = "https://acq.test/env",
                headers = { ["content-type"] = "application/json" },
                body = json_encode({ language = inputs.env.language, tz = inputs.env.tz_offset })
            })
            return { state = "failed", reason = "rejected" }
        end
        return { state = "pending" }
        "#,
    )
}
