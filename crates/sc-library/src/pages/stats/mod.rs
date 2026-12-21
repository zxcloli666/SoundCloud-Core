mod recap;
mod rhythm;
mod timeline;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::keys::StatsPeriod;

pub use recap::{
    RECAP_MIN_PLAYS, RecapRhythm, RecapSlideKind, RecapSummary, build_recap, recap_window_year,
};
pub use rhythm::{ListenerKind, Rhythm, RhythmCell};
pub use timeline::{TimelineBar, TimelinePoint};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum StatsUnit {
    Day,
    Month,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case", default)]
pub struct StatsTotals {
    pub plays: u64,
    #[serde(alias = "listenedMs")]
    pub listened_ms: u64,
    pub tracks: u64,
    pub artists: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct StatsDelta {
    pub plays: Option<i64>,
    pub listened_ms: Option<i64>,
    pub tracks: Option<i64>,
    pub artists: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct TopTrack {
    #[serde(alias = "trackUrn")]
    pub track_urn: String,
    #[serde(default)]
    pub title: String,
    #[serde(default, alias = "artistName")]
    pub artist_name: String,
    #[serde(default, alias = "artistUrn")]
    pub artist_urn: Option<String>,
    #[serde(default, alias = "artworkUrl")]
    pub artwork_url: Option<String>,
    #[serde(default)]
    pub duration: u64,
    #[serde(default)]
    pub plays: u64,
    #[serde(default, alias = "listenedMs")]
    pub listened_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct TopArtist {
    #[serde(default, alias = "artistName")]
    pub artist_name: String,
    #[serde(default, alias = "artistUrn")]
    pub artist_urn: Option<String>,
    #[serde(default, alias = "artworkUrl")]
    pub artwork_url: Option<String>,
    #[serde(default)]
    pub plays: u64,
    #[serde(default)]
    pub tracks: u64,
    #[serde(default, alias = "listenedMs")]
    pub listened_ms: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) struct RawStats {
    period: StatsPeriod,
    unit: StatsUnit,
    from: String,
    to: String,
    #[serde(default)]
    totals: StatsTotals,
    #[serde(default)]
    previous: Option<StatsTotals>,
    #[serde(default, alias = "topTracks")]
    top_tracks: Vec<TopTrack>,
    #[serde(default, alias = "topArtists")]
    top_artists: Vec<TopArtist>,
    #[serde(default)]
    timeline: Vec<TimelinePoint>,
    #[serde(default)]
    rhythm: Vec<RhythmCell>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct Stats {
    pub period: StatsPeriod,
    pub unit: StatsUnit,
    pub from: String,
    pub to: String,
    pub totals: StatsTotals,
    pub previous: Option<StatsTotals>,
    pub delta: StatsDelta,
    pub top_tracks: Vec<TopTrack>,
    pub top_artists: Vec<TopArtist>,
    pub bars: Vec<TimelineBar>,
    pub rhythm: Rhythm,
}

impl RawStats {
    pub fn build(self) -> Stats {
        let previous = self.previous;
        let delta = StatsDelta {
            plays: delta_percent(self.totals.plays, previous.map(|totals| totals.plays)),
            listened_ms: delta_percent(
                self.totals.listened_ms,
                previous.map(|totals| totals.listened_ms),
            ),
            tracks: delta_percent(self.totals.tracks, previous.map(|totals| totals.tracks)),
            artists: delta_percent(self.totals.artists, previous.map(|totals| totals.artists)),
        };
        Stats {
            bars: timeline::fill(&self.from, &self.to, self.unit, &self.timeline),
            rhythm: rhythm::build(&self.rhythm),
            period: self.period,
            unit: self.unit,
            from: self.from,
            to: self.to,
            totals: self.totals,
            previous,
            delta,
            top_tracks: self.top_tracks,
            top_artists: self.top_artists,
        }
    }
}

pub(crate) fn delta_percent(current: u64, previous: Option<u64>) -> Option<i64> {
    let previous = previous.filter(|previous| *previous > 0)? as f64;
    Some(((current as f64 - previous) / previous * 100.0).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delta_needs_a_previous_value() {
        assert_eq!(delta_percent(150, Some(100)), Some(50));
        assert_eq!(delta_percent(50, Some(100)), Some(-50));
        assert_eq!(delta_percent(1, Some(3)), Some(-67));
        assert_eq!(delta_percent(10, Some(0)), None);
        assert_eq!(delta_percent(10, None), None);
    }
}
