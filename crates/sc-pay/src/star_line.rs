use crate::format::{pass_date, short_date};
use crate::status::{PayEndLevel, PayStarStatus};
use crate::text::PayText;

pub(crate) fn star_line(status: &PayStarStatus, tz_offset: i32) -> PayText {
    match status {
        PayStarStatus::Open { .. } => PayText::plain("pay.star_active"),
        PayStarStatus::Renews {
            trial_until: Some(until),
            ..
        } => PayText::plain("pay.trial_until").arg("date", short_date(*until, tz_offset)),
        PayStarStatus::Renews { at, charge, .. } => PayText::plain("pay.status_renews")
            .arg("date", short_date(*at, tz_offset))
            .arg("charge", charge),
        PayStarStatus::Relink { .. } => PayText::plain("pay.status_relink"),
        PayStarStatus::Confirm { .. } => PayText::plain("pay.status_confirm"),
        PayStarStatus::Ends {
            at,
            level: PayEndLevel::Calm,
            ..
        } => PayText::plain("pay.star_until").arg("date", pass_date(Some(*at), tz_offset)),
        PayStarStatus::Ends { days, .. } => {
            PayText::counted("pay.moment_expiry_left", i64::from(*days))
        }
    }
}
