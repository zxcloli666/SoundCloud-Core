use sc_model::{IndexState, StorageQuality, StorageState, TrackScdMeta};
use serde::Serialize;
use ts_rs::TS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum RatingTier {
    Analyzed,
    Cached,
    Pending,
    TooLong,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum RatingQuality {
    Hq,
    Uq,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct TrackRating {
    pub tier: RatingTier,
    pub quality: Option<RatingQuality>,
}

pub fn rating_of(meta: &TrackScdMeta) -> TrackRating {
    let tier = tier_of(meta);
    let stored = match meta.storage_quality {
        Some(StorageQuality::Hq) => Some(RatingQuality::Hq),
        Some(StorageQuality::Uq) => Some(RatingQuality::Uq),
        _ => None,
    };
    let quality = stored.filter(|_| matches!(tier, RatingTier::Analyzed | RatingTier::Cached));
    TrackRating { tier, quality }
}

fn tier_of(meta: &TrackScdMeta) -> RatingTier {
    let storage = meta.storage_state;
    let index = meta.index_state;
    if storage == StorageState::TooLong || index == IndexState::TooLong {
        return RatingTier::TooLong;
    }
    if matches!(storage, StorageState::Failed | StorageState::Missing)
        || index == IndexState::Failed
    {
        return RatingTier::Failed;
    }
    if storage == StorageState::Ok {
        return if index == IndexState::Indexed {
            RatingTier::Analyzed
        } else {
            RatingTier::Cached
        };
    }
    RatingTier::Pending
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn meta(storage: &str, index: &str, quality: Option<&str>) -> TrackScdMeta {
        serde_json::from_value(json!({
            "storage_state": storage,
            "index_state": index,
            "enrich_state": "done",
            "storage_quality": quality,
        }))
        .unwrap()
    }

    fn tier(storage: &str, index: &str) -> RatingTier {
        rating_of(&meta(storage, index, None)).tier
    }

    #[test]
    fn the_worst_state_decides_the_letter() {
        assert_eq!(tier("ok", "indexed"), RatingTier::Analyzed);
        assert_eq!(tier("ok", "pending"), RatingTier::Cached);
        assert_eq!(tier("pending", "indexed"), RatingTier::Pending);
        assert_eq!(tier("ok", "failed"), RatingTier::Failed);
        assert_eq!(tier("missing", "indexed"), RatingTier::Failed);
        assert_eq!(tier("ok", "too_long"), RatingTier::TooLong);
    }

    #[test]
    fn the_dot_is_only_for_a_stored_hq_or_uq_copy() {
        let quality =
            |storage, index, stored| rating_of(&meta(storage, index, Some(stored))).quality;
        assert_eq!(quality("ok", "indexed", "hq"), Some(RatingQuality::Hq));
        assert_eq!(quality("ok", "pending", "uq"), Some(RatingQuality::Uq));
        assert_eq!(quality("ok", "indexed", "sq"), None);
        assert_eq!(quality("failed", "indexed", "hq"), None);
        assert_eq!(quality("pending", "indexed", "hq"), None);
    }
}
