use std::cmp::Ordering;

use chrono::{DateTime, NaiveDate};
use sc_model::Track;
use sc_settings::TrackSort;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::entities::Entities;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum LibraryArrangeMode {
    Reverse,
    Title,
    Artist,
    Duration,
}

impl From<LibraryArrangeMode> for TrackSort {
    fn from(mode: LibraryArrangeMode) -> Self {
        match mode {
            LibraryArrangeMode::Reverse => Self::Reverse,
            LibraryArrangeMode::Title => Self::Title,
            LibraryArrangeMode::Artist => Self::Artist,
            LibraryArrangeMode::Duration => Self::Duration,
        }
    }
}

pub(crate) fn sort_urns(urns: &mut [String], sort: TrackSort, entities: &Entities) {
    if sort == TrackSort::Default || urns.len() < 2 {
        return;
    }
    if sort == TrackSort::Reverse {
        urns.reverse();
        return;
    }
    let mut rows: Vec<(usize, String, Option<Track>)> = urns
        .iter()
        .enumerate()
        .map(|(index, urn)| (index, urn.clone(), entities.track(urn)))
        .collect();
    match sort {
        TrackSort::Default | TrackSort::Reverse => {}
        TrackSort::Title => rows.sort_by(cmp_title),
        TrackSort::Artist => rows.sort_by(cmp_artist),
        TrackSort::Duration => rows.sort_by(cmp_duration),
        TrackSort::Released => sort_metric_desc(&mut rows, released_ms),
        TrackSort::Plays => sort_metric_desc(&mut rows, |t| t.playback_count.map(i64::from)),
        TrackSort::Likes => sort_metric_desc(&mut rows, |t| {
            t.favoritings_count.or(t.likes_count).map(i64::from)
        }),
        TrackSort::Reposts => sort_metric_desc(&mut rows, |t| t.reposts_count.map(i64::from)),
    }
    for (slot, (_, urn, _)) in urns.iter_mut().zip(rows) {
        *slot = urn;
    }
}

pub(crate) fn arrange_urns(
    urns: &[String],
    mode: LibraryArrangeMode,
    entities: &Entities,
) -> Vec<String> {
    let mut out = urns.to_vec();
    sort_urns(&mut out, mode.into(), entities);
    out
}

fn sort_metric_desc(
    rows: &mut [(usize, String, Option<Track>)],
    metric: impl Fn(&Track) -> Option<i64>,
) {
    rows.sort_by(|(idx_a, _, a), (idx_b, _, b)| {
        let va = a.as_ref().and_then(&metric);
        let vb = b.as_ref().and_then(&metric);
        match (va, vb) {
            (Some(va), Some(vb)) => vb.cmp(&va).then_with(|| idx_a.cmp(idx_b)),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => idx_a.cmp(idx_b),
        }
    });
}

fn cmp_title(a: &(usize, String, Option<Track>), b: &(usize, String, Option<Track>)) -> Ordering {
    cmp_tracks(a, b, |ta, tb| cmp_natural(&ta.title, &tb.title))
}

fn cmp_artist(a: &(usize, String, Option<Track>), b: &(usize, String, Option<Track>)) -> Ordering {
    cmp_tracks(a, b, |ta, tb| {
        cmp_natural(&ta.user.username, &tb.user.username)
            .then_with(|| cmp_natural(&ta.title, &tb.title))
    })
}

fn cmp_duration(
    a: &(usize, String, Option<Track>),
    b: &(usize, String, Option<Track>),
) -> Ordering {
    cmp_tracks(a, b, |ta, tb| {
        ta.duration
            .cmp(&tb.duration)
            .then_with(|| cmp_natural(&ta.title, &tb.title))
    })
}

fn cmp_tracks(
    (idx_a, _, a): &(usize, String, Option<Track>),
    (idx_b, _, b): &(usize, String, Option<Track>),
    cmp: impl FnOnce(&Track, &Track) -> Ordering,
) -> Ordering {
    match (a, b) {
        (Some(ta), Some(tb)) => cmp(ta, tb).then_with(|| idx_a.cmp(idx_b)),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => idx_a.cmp(idx_b),
    }
}

fn released_ms(track: &Track) -> Option<i64> {
    let text = track
        .enrichment
        .as_ref()
        .and_then(|e| e.release_date.as_deref())
        .filter(|s| !s.is_empty())
        .or_else(|| track.release_date.as_deref().filter(|s| !s.is_empty()))
        .or_else(|| track.created_at.as_deref().filter(|s| !s.is_empty()))?;
    parse_date_ms(text)
}

fn parse_date_ms(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let ms = DateTime::parse_from_rfc3339(trimmed)
        .or_else(|_| DateTime::parse_from_str(trimmed, "%Y/%m/%d %H:%M:%S %z"))
        .map(|dt| dt.timestamp_millis())
        .or_else(|_| {
            NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
                .or_else(|_| NaiveDate::parse_from_str(trimmed, "%Y/%m/%d"))
                .map(|date| {
                    date.and_hms_opt(0, 0, 0)
                        .expect("midnight is valid")
                        .and_utc()
                        .timestamp_millis()
                })
        })
        .ok()?;
    (ms != 0).then_some(ms)
}

fn cmp_natural(a: &str, b: &str) -> Ordering {
    let fa = fold_base(a);
    let fb = fold_base(b);
    let mut ia = fa.chars().peekable();
    let mut ib = fb.chars().peekable();
    loop {
        match (ia.peek().copied(), ib.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let da = take_digits(&mut ia);
                let db = take_digits(&mut ib);
                let ord = cmp_digits(&da, &db);
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(ca), Some(cb)) => {
                ia.next();
                ib.next();
                let ord = ca.cmp(&cb);
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

fn fold_base(text: &str) -> String {
    text.nfkd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

fn take_digits(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut out = String::new();
    while let Some(&c) = chars.peek() {
        if !c.is_ascii_digit() {
            break;
        }
        out.push(c);
        chars.next();
    }
    out
}

fn cmp_digits(a: &str, b: &str) -> Ordering {
    let ta = a.trim_start_matches('0');
    let tb = b.trim_start_matches('0');
    ta.len()
        .cmp(&tb.len())
        .then_with(|| ta.cmp(tb))
        .then_with(|| a.len().cmp(&b.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order_handles_numbers_case_and_accents() {
        assert_eq!(cmp_natural("Track 2", "Track 10"), Ordering::Less);
        assert_eq!(cmp_natural("Café", "cafe"), Ordering::Equal);
        assert_eq!(cmp_natural("beta", "Alpha"), Ordering::Greater);
    }

    #[test]
    fn date_parser_handles_iso_sc_and_date_only_formats() {
        assert!(parse_date_ms("2024-05-28T12:00:00Z").is_some());
        assert!(parse_date_ms("2024/05/28 12:00:00 +0000").is_some());
        assert!(parse_date_ms("2024-05-28").is_some());
        assert_eq!(parse_date_ms(""), None);
        assert_eq!(parse_date_ms("bad"), None);
        assert!(parse_date_ms("2024-05-28").unwrap() > parse_date_ms("2023-01-01").unwrap());
    }
}
