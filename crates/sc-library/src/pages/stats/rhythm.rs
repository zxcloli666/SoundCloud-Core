use serde::{Deserialize, Serialize};
use ts_rs::TS;

const KINDS: [ListenerKind; 4] = [
    ListenerKind::Night,
    ListenerKind::Morning,
    ListenerKind::Day,
    ListenerKind::Evening,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct RhythmCell {
    pub weekday: i32,
    pub hour: i32,
    #[serde(default)]
    pub plays: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ListenerKind {
    Night,
    Morning,
    Day,
    Evening,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct Rhythm {
    pub grid: Vec<Vec<u64>>,
    pub hours: Vec<u64>,
    pub weekdays: Vec<u64>,
    pub max: u64,
    pub total: u64,
    pub peak_hour: usize,
    pub peak_weekday: usize,
    pub kind: ListenerKind,
    pub kind_share: f64,
}

pub(super) fn build(cells: &[RhythmCell]) -> Rhythm {
    let mut grid = vec![vec![0u64; 24]; 7];
    for cell in cells {
        if (1..=7).contains(&cell.weekday) && (0..24).contains(&cell.hour) {
            grid[(cell.weekday - 1) as usize][cell.hour as usize] += cell.plays;
        }
    }
    let hours: Vec<u64> = (0..24)
        .map(|hour| grid.iter().map(|row| row[hour]).sum())
        .collect();
    let weekdays: Vec<u64> = grid.iter().map(|row| row.iter().sum()).collect();
    let total: u64 = weekdays.iter().sum();
    let mut by_kind = [0u64; 4];
    for (hour, plays) in hours.iter().enumerate() {
        by_kind[kind_of_hour(hour)] += plays;
    }
    let kind = arg_max(&by_kind);
    let max = grid.iter().flatten().copied().max().unwrap_or(0).max(1);
    Rhythm {
        peak_hour: arg_max(&hours),
        peak_weekday: arg_max(&weekdays),
        kind: KINDS[kind],
        kind_share: if total > 0 {
            by_kind[kind] as f64 / total as f64
        } else {
            0.0
        },
        grid,
        hours,
        weekdays,
        max,
        total,
    }
}

fn kind_of_hour(hour: usize) -> usize {
    match hour {
        0..5 => 0,
        5..12 => 1,
        12..18 => 2,
        _ => 3,
    }
}

fn arg_max(values: &[u64]) -> usize {
    let mut best = 0;
    for (at, value) in values.iter().enumerate() {
        if *value > values[best] {
            best = at;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(weekday: i32, hour: i32, plays: u64) -> RhythmCell {
        RhythmCell {
            weekday,
            hour,
            plays,
        }
    }

    #[test]
    fn the_grid_sums_into_hours_and_weekdays() {
        let rhythm = build(&[
            cell(1, 22, 4),
            cell(3, 9, 2),
            cell(3, 22, 1),
            cell(8, 1, 50),
            cell(2, 24, 50),
        ]);
        assert_eq!(rhythm.grid[0][22], 4);
        assert_eq!(rhythm.hours[22], 5);
        assert_eq!(rhythm.weekdays, vec![4, 0, 3, 0, 0, 0, 0]);
        assert_eq!(rhythm.total, 7);
        assert_eq!(rhythm.max, 4);
        assert_eq!(rhythm.peak_hour, 22);
        assert_eq!(rhythm.peak_weekday, 0);
        assert_eq!(rhythm.kind, ListenerKind::Evening);
        assert!((rhythm.kind_share - 5.0 / 7.0).abs() < 1e-9);
    }

    #[test]
    fn an_empty_rhythm_keeps_the_first_kind() {
        let rhythm = build(&[]);
        assert_eq!(rhythm.max, 1);
        assert_eq!(rhythm.kind, ListenerKind::Night);
        assert_eq!(rhythm.kind_share, 0.0);
        assert_eq!(rhythm.peak_hour, 0);
    }
}
