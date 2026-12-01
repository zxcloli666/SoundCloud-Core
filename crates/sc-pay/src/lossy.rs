use serde::de::{Deserialize, DeserializeOwned, Deserializer};
use serde_json::Value;

pub(crate) fn list<'de, D, T>(de: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let raw = Vec::<Value>::deserialize(de)?;
    Ok(raw
        .into_iter()
        .filter_map(|item| serde_json::from_value(item).ok())
        .collect())
}

pub(crate) fn single<'de, D, T>(de: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let raw = Option::<Value>::deserialize(de)?;
    Ok(raw.and_then(|item| serde_json::from_value(item).ok()))
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use crate::types::{PayMethod, PayOrderStatus, PaySource, PaySourceCategory};
    use crate::wire::{BindStepPayload, BindStepState, PlansPayload, SubscriptionPayload};

    #[test]
    fn unknown_list_entries_are_skipped_not_fatal() {
        let plans: PlansPayload = serde_json::from_value(serde_json::json!({
            "plans": [],
            "shared": [
                { "tier": "mega", "seats": 9, "plans": [] },
                { "tier": "duo", "seats": 1, "plans": [] }
            ],
            "methods": [
                { "id": "teleport", "tag": "ru", "currency": "RUB", "flow": "open",
                  "bind": null, "renew_plans": [], "period_days": null, "gift": true, "shared": true },
                { "id": "sbp", "tag": "mars", "currency": "RUB", "flow": "open",
                  "bind": null, "renew_plans": [], "period_days": null, "gift": true, "shared": true },
                { "id": "sbp", "tag": "ru", "currency": "RUB", "flow": "qr",
                  "bind": null, "renew_plans": [], "period_days": null, "gift": true, "shared": true }
            ]
        }))
        .unwrap();
        assert_eq!(plans.shared.len(), 1);
        let methods: Vec<&PayMethod> = plans.methods.iter().collect();
        assert_eq!(methods.len(), 1);
    }

    #[test]
    fn unknown_single_values_fall_back() {
        let sub: SubscriptionPayload = serde_json::from_value(serde_json::json!({
            "premium": true,
            "premium_until": 5,
            "star_since": null,
            "last_ended_at": null,
            "sources": [
                { "category": "lottery", "ends_at": 7, "renews": false },
                { "category": "paid", "ends_at": 9, "renews": true }
            ],
            "renewal": { "at": 1, "amount_minor": 1, "currency": "RUB", "period_days": 30,
                         "method": "teleport", "trial": false, "relink": false, "needs_confirm": false },
            "trial": { "available": false, "days": 7, "methods": ["sbp", "teleport"],
                       "reason": null, "active": null },
            "discord": null
        }))
        .unwrap();
        let sources: Vec<&PaySource> = sub.sources.iter().collect();
        assert_eq!(sources[0].category, PaySourceCategory::Other);
        assert_eq!(sources[1].category, PaySourceCategory::Paid);
        assert!(sub.renewal.is_none());
        assert_eq!(sub.trial.methods.len(), 1);

        let step =
            BindStepPayload::deserialize(serde_json::json!({ "state": "rebooting" })).unwrap();
        assert_eq!(step.state, BindStepState::Pending);
        let status: PayOrderStatus = serde_json::from_value(serde_json::json!("on_fire")).unwrap();
        assert!(!status.is_terminal());
    }
}
