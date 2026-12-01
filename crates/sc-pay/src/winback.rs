use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::format::pass_date;
use crate::moments::{PayCta, PayYearOffer};
use crate::text::PayText;
use crate::types::PayIntent;

const RECENT_SEC: i64 = 30 * 86_400;
const LANES: [(&str, f64, f64); 3] = [
    ("sound", 1.0, 0.62),
    ("go_plus", 1.0, 0.0),
    ("sync", 1.0, 0.18),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct PayWinbackLane {
    pub star_share: f64,
    pub free_share: f64,
    pub star: PayText,
    pub free: PayText,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct PayWinbackView {
    pub open: bool,
    pub key: String,
    #[ts(type = "number")]
    pub ended_at: i64,
    pub date: String,
    pub title: Option<PayText>,
    pub later: Option<PayText>,
    pub cta: Option<PayCta>,
    pub year: Option<PayYearOffer>,
    pub lanes: Vec<PayWinbackLane>,
}

pub(crate) fn winback_key(ended_at: i64) -> String {
    format!("winback:{ended_at}")
}

pub(crate) fn winback_due(ended_at: i64, now_secs: i64) -> bool {
    ended_at > 0 && now_secs - ended_at < RECENT_SEC
}

pub(crate) fn winback_view(
    ended_at: i64,
    tz_offset: i32,
    year: Option<PayYearOffer>,
) -> PayWinbackView {
    PayWinbackView {
        open: true,
        key: winback_key(ended_at),
        ended_at,
        date: pass_date(Some(ended_at), tz_offset),
        title: Some(PayText::plain("pay.moment_winback_title")),
        later: Some(PayText::plain("pay.moment_later")),
        cta: Some(PayCta {
            intent: PayIntent::Buy,
            label: PayText::plain("pay.moment_get_star"),
        }),
        year,
        lanes: LANES
            .iter()
            .map(|&(name, star_share, free_share)| PayWinbackLane {
                star_share,
                free_share,
                star: PayText::plain(&format!("pay.moment_winback_{name}_star")),
                free: PayText::plain(&format!("pay.moment_winback_{name}_free")),
            })
            .collect(),
    }
}
