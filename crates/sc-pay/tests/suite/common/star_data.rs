use std::sync::{Arc, Mutex};

use sc_api::testing::{Hit, Reply};
use serde_json::{Value, json};

use super::fixtures::{binds_payload, plans_payload, shared_none_payload, trial_available};

pub struct Sub {
    pub premium: bool,
    pub until: i64,
    pub since: Option<i64>,
    pub ended: Option<i64>,
    pub category: &'static str,
    pub renews: bool,
    pub renewal: Value,
    pub discord: Value,
}

impl Sub {
    pub fn free() -> Self {
        Self {
            premium: false,
            until: 0,
            since: None,
            ended: None,
            category: "paid",
            renews: false,
            renewal: Value::Null,
            discord: Value::Null,
        }
    }

    pub fn star(until: i64, since: Option<i64>) -> Self {
        Self {
            premium: true,
            until,
            since,
            ..Self::free()
        }
    }

    pub fn json(&self) -> Value {
        json!({
            "api": 2,
            "premium": self.premium,
            "premium_until": self.until,
            "star_since": self.since,
            "last_ended_at": self.ended,
            "sources": if self.premium {
                json!([{ "category": self.category, "ends_at": self.until, "renews": self.renews }])
            } else {
                json!([])
            },
            "renewal": self.renewal,
            "trial": trial_available(),
            "discord": self.discord,
        })
    }
}

pub fn renewal(at: i64, trial: bool) -> Value {
    json!({
        "at": at,
        "amount_minor": 299,
        "currency": "RUB",
        "period_days": 30,
        "method": "card_ru",
        "trial": trial,
        "relink": false,
        "needs_confirm": false,
    })
}

pub fn offer_json(id: &str, ends_at: Option<i64>) -> Value {
    json!({
        "api": 2,
        "offer": {
            "id": id,
            "plan_id": "m1",
            "price": { "RUB": 99, "USD": 149 },
            "list_price": { "RUB": 199, "USD": 299 },
            "currency": "RUB",
            "requires_bind": true,
            "grant_days": 30,
            "renews_at_price": { "RUB": 199, "USD": 299 },
            "ends_at": ends_at,
            "proof": { "plays": 12, "days": 3 },
        }
    })
}

pub fn no_offer() -> Value {
    json!({ "api": 2, "offer": null })
}

pub fn ok(body: &Value) -> Reply {
    Reply::json(200, &body.to_string())
}

pub fn base(path: &str, sub: &Value) -> Option<Reply> {
    let body = match path {
        "/api/plans" => plans_payload(),
        "/api/me/subscription" => sub.clone(),
        "/api/binds" => binds_payload("none", "none"),
        "/api/shared" => shared_none_payload(),
        _ => return None,
    };
    Some(ok(&body))
}

pub fn gone(_: &Hit) -> Reply {
    Reply::json(404, r#"{"message":"not_found"}"#)
}

#[derive(Clone)]
pub struct World {
    pub sub: Arc<Mutex<Value>>,
    pub offer: Arc<Mutex<Value>>,
    pub started: Arc<Mutex<Value>>,
}

impl World {
    pub fn new(sub: &Sub) -> Self {
        Self {
            sub: Arc::new(Mutex::new(sub.json())),
            offer: Arc::new(Mutex::new(no_offer())),
            started: Arc::new(Mutex::new(no_offer())),
        }
    }

    pub fn set_sub(&self, sub: &Sub) {
        *self.sub.lock().unwrap() = sub.json();
    }

    pub fn handler(&self) -> impl Fn(&Hit) -> Reply + Send + Sync + use<> {
        let world = self.clone();
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            if path == "/api/me/offer" {
                return ok(&world.offer.lock().unwrap());
            }
            if path.ends_with("/shown") {
                return ok(&world.started.lock().unwrap());
            }
            if path.ends_with("/dismiss") {
                return ok(&no_offer());
            }
            let sub = world.sub.lock().unwrap().clone();
            base(path, &sub).unwrap_or_else(|| gone(hit))
        }
    }
}
