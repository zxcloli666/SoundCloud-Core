use std::collections::HashMap;

use chrono::{Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::StatsUnit;

const MAX_BARS: usize = 400;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct TimelinePoint {
    pub date: String,
    #[serde(default)]
    pub plays: u64,
    #[serde(default, alias = "listenedMs")]
    pub listened_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct TimelineBar {
    pub key: String,
    pub plays: u64,
    pub listened_ms: u64,
}

pub(super) fn fill(
    from: &str,
    to: &str,
    unit: StatsUnit,
    points: &[TimelinePoint],
) -> Vec<TimelineBar> {
    let by_key: HashMap<&str, &TimelinePoint> = points
        .iter()
        .map(|point| (point.date.as_str(), point))
        .collect();
    let (Some(mut cursor), Some(end)) = (local_date(from), local_date(to)) else {
        return Vec::new();
    };
    let mut bars = Vec::new();
    while cursor <= end && bars.len() < MAX_BARS {
        let key = cursor.format("%Y-%m-%d").to_string();
        let point = by_key.get(key.as_str());
        bars.push(TimelineBar {
            plays: point.map_or(0, |point| point.plays),
            listened_ms: point.map_or(0, |point| point.listened_ms),
            key,
        });
        let next = match unit {
            StatsUnit::Day => cursor.succ_opt(),
            StatsUnit::Month => cursor.checked_add_months(Months::new(1)),
        };
        let Some(next) = next else {
            break;
        };
        cursor = next;
    }
    bars
}

fn local_date(value: &str) -> Option<NaiveDate> {
    let mut parts = value.split('-').map(|part| part.trim().parse::<i64>().ok());
    let year = parts.next().flatten()?;
    let month = parts
        .next()
        .flatten()
        .filter(|month| *month > 0)
        .unwrap_or(1);
    let day = parts.next().flatten().filter(|day| *day > 0).unwrap_or(1);
    let first = NaiveDate::from_ymd_opt(i32::try_from(year).ok()?, 1, 1)?;
    let month = first.checked_add_months(Months::new(u32::try_from(month - 1).ok()?))?;
    month.checked_add_days(Days::new(u64::try_from(day - 1).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(date: &str, plays: u64) -> TimelinePoint {
        TimelinePoint {
            date: date.into(),
            plays,
            listened_ms: plays * 1000,
        }
    }

    #[test]
    fn missing_days_become_empty_bars() {
        let bars = fill(
            "2026-02-27",
            "2026-03-02",
            StatsUnit::Day,
            &[point("2026-02-28", 3), point("2026-03-02", 1)],
        );
        let keys: Vec<&str> = bars.iter().map(|bar| bar.key.as_str()).collect();
        assert_eq!(
            keys,
            ["2026-02-27", "2026-02-28", "2026-03-01", "2026-03-02"]
        );
        let plays: Vec<u64> = bars.iter().map(|bar| bar.plays).collect();
        assert_eq!(plays, [0, 3, 0, 1]);
        assert_eq!(bars[1].listened_ms, 3000);
    }

    #[test]
    fn months_step_by_month_from_the_first() {
        let bars = fill(
            "2025-11-01",
            "2026-02-01",
            StatsUnit::Month,
            &[point("2026-01-01", 7)],
        );
        let keys: Vec<&str> = bars.iter().map(|bar| bar.key.as_str()).collect();
        assert_eq!(
            keys,
            ["2025-11-01", "2025-12-01", "2026-01-01", "2026-02-01"]
        );
        assert_eq!(bars[2].plays, 7);
    }

    #[test]
    fn the_bars_stop_at_four_hundred() {
        let bars = fill("2020-01-01", "2026-01-01", StatsUnit::Day, &[]);
        assert_eq!(bars.len(), 400);
        assert!(fill("bad", "2026-01-01", StatsUnit::Day, &[]).is_empty());
    }

    #[test]
    fn a_date_overflows_like_the_old_local_date() {
        assert_eq!(
            local_date("2026-02-30"),
            NaiveDate::from_ymd_opt(2026, 3, 2)
        );
        assert_eq!(local_date("2026"), NaiveDate::from_ymd_opt(2026, 1, 1));
    }
}
