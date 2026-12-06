use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{ListenerKind, Stats, TopArtist, TopTrack};

pub const RECAP_MIN_PLAYS: u64 = 20;
const LAST_JANUARY_DAY: u32 = 10;
const TOP_TRACKS_CAP: usize = 5;
const TRACKS_SLIDE_MIN: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum RecapSlideKind {
    Intro,
    Time,
    Artist,
    Tracks,
    Rhythm,
    Share,
    Outro,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecapRhythm {
    pub kind: ListenerKind,
    pub kind_share_pct: u32,
    pub peak_weekday: usize,
    pub peak_hour: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct RecapSummary {
    pub year: i32,
    pub next_year: i32,
    pub ready: bool,
    pub plays: u64,
    pub minutes: u64,
    pub hours: u64,
    pub days: u64,
    pub tracks_count: u64,
    pub artists_count: u64,
    pub top_artist: Option<TopArtist>,
    pub top_tracks: Vec<TopTrack>,
    pub rhythm: Option<RecapRhythm>,
    pub slides: Vec<RecapSlideKind>,
}

pub fn recap_window_year(year: i32, month: u32, day: u32) -> Option<i32> {
    match month {
        12 => Some(year),
        1 if day <= LAST_JANUARY_DAY => Some(year - 1),
        _ => None,
    }
}

pub fn build_recap(stats: &Stats, year: i32) -> RecapSummary {
    let minutes = (stats.totals.listened_ms as f64 / 60_000.0).round() as u64;
    let hours = minutes / 60;
    let days = minutes / 1440;
    let ready = stats.totals.plays >= RECAP_MIN_PLAYS;
    let top_artist = stats.top_artists.first().cloned();
    let top_tracks: Vec<TopTrack> = stats
        .top_tracks
        .iter()
        .take(TOP_TRACKS_CAP)
        .cloned()
        .collect();
    let rhythm = (stats.rhythm.total > 0).then(|| RecapRhythm {
        kind: stats.rhythm.kind,
        kind_share_pct: (stats.rhythm.kind_share * 100.0).round() as u32,
        peak_weekday: stats.rhythm.peak_weekday,
        peak_hour: stats.rhythm.peak_hour,
    });
    let mut slides = vec![RecapSlideKind::Intro, RecapSlideKind::Time];
    if top_artist.is_some() {
        slides.push(RecapSlideKind::Artist);
    }
    if top_tracks.len() >= TRACKS_SLIDE_MIN {
        slides.push(RecapSlideKind::Tracks);
    }
    if rhythm.is_some() {
        slides.push(RecapSlideKind::Rhythm);
    }
    slides.push(RecapSlideKind::Share);
    slides.push(RecapSlideKind::Outro);

    RecapSummary {
        year,
        next_year: year + 1,
        ready,
        plays: stats.totals.plays,
        minutes,
        hours,
        days,
        tracks_count: stats.totals.tracks,
        artists_count: stats.totals.artists,
        top_artist,
        top_tracks,
        rhythm,
        slides,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::StatsPeriod;
    use crate::pages::stats::{Rhythm, StatsDelta, StatsTotals, StatsUnit};

    fn sample_stats(
        plays: u64,
        listened_ms: u64,
        artists: usize,
        tracks: usize,
        rhythm: u64,
    ) -> Stats {
        Stats {
            period: StatsPeriod::Year,
            unit: StatsUnit::Month,
            from: "2026-01".into(),
            to: "2026-12".into(),
            totals: StatsTotals {
                plays,
                listened_ms,
                tracks: tracks as u64,
                artists: artists as u64,
            },
            previous: None,
            delta: StatsDelta::default(),
            top_tracks: (0..tracks)
                .map(|i| TopTrack {
                    track_urn: format!("soundcloud:tracks:{i}"),
                    title: format!("Track {i}"),
                    artist_name: "Artist".into(),
                    artist_urn: None,
                    artwork_url: None,
                    duration: 180_000,
                    plays: 10,
                    listened_ms: 1_800_000,
                })
                .collect(),
            top_artists: (0..artists)
                .map(|i| TopArtist {
                    artist_name: format!("Artist {i}"),
                    artist_urn: None,
                    artwork_url: None,
                    plays: 25,
                    tracks: 4,
                    listened_ms: 4_500_000,
                })
                .collect(),
            bars: Vec::new(),
            rhythm: Rhythm {
                grid: vec![vec![0; 24]; 7],
                hours: vec![0; 24],
                weekdays: vec![0; 7],
                max: 1,
                total: rhythm,
                peak_hour: 22,
                peak_weekday: 5,
                kind: ListenerKind::Evening,
                kind_share: 0.64,
            },
        }
    }

    #[test]
    fn recap_window_covers_december_and_early_january() {
        assert_eq!(recap_window_year(2026, 12, 1), Some(2026));
        assert_eq!(recap_window_year(2027, 1, 10), Some(2026));
        assert_eq!(recap_window_year(2027, 1, 11), None);
        assert_eq!(recap_window_year(2026, 6, 15), None);
    }

    #[test]
    fn build_recap_computes_time_and_slides() {
        let stats = sample_stats(120, 412_000_000, 3, 7, 120);
        let recap = build_recap(&stats, 2026);
        assert!(recap.ready);
        assert_eq!(recap.year, 2026);
        assert_eq!(recap.next_year, 2027);
        assert_eq!(recap.minutes, 6867);
        assert_eq!(recap.hours, 114);
        assert_eq!(recap.days, 4);
        assert_eq!(recap.top_tracks.len(), 5);
        assert_eq!(recap.rhythm.unwrap().kind_share_pct, 64);
        assert_eq!(
            recap.slides,
            vec![
                RecapSlideKind::Intro,
                RecapSlideKind::Time,
                RecapSlideKind::Artist,
                RecapSlideKind::Tracks,
                RecapSlideKind::Rhythm,
                RecapSlideKind::Share,
                RecapSlideKind::Outro,
            ]
        );
    }

    #[test]
    fn build_recap_omits_empty_optional_slides_and_marks_not_ready() {
        let stats = sample_stats(5, 900_000, 0, 2, 0);
        let recap = build_recap(&stats, 2026);
        assert!(!recap.ready);
        assert_eq!(
            recap.slides,
            vec![
                RecapSlideKind::Intro,
                RecapSlideKind::Time,
                RecapSlideKind::Share,
                RecapSlideKind::Outro,
            ]
        );
    }
}
