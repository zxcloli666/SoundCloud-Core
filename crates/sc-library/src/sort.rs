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
    if matches!(
        sort,
        TrackSort::Artist | TrackSort::Title | TrackSort::Duration
    ) {
        sort_display(urns, entities, sort);
        return;
    }
    let mut rows: Vec<(usize, String, Option<Track>)> = urns
        .iter()
        .enumerate()
        .map(|(index, urn)| (index, urn.clone(), entities.track(urn)))
        .collect();
    match sort {
        TrackSort::Default
        | TrackSort::Reverse
        | TrackSort::Artist
        | TrackSort::Title
        | TrackSort::Duration => {}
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

fn display_key(display: &str, fallback: &str) -> String {
    let clean = display.trim();
    fold_base(if clean.is_empty() {
        fallback.trim()
    } else {
        clean
    })
}

fn sort_display(urns: &mut [String], entities: &Entities, sort: TrackSort) {
    let mut rows: Vec<_> = urns
        .iter()
        .map(|urn| {
            let keys = entities.tracks.read(urn, |entity| {
                let artist = (sort == TrackSort::Artist)
                    .then(|| display_key(&entity.display.artist_line, &entity.track.user.username));
                let title = display_key(&entity.display.title, &entity.track.title);
                (artist, title, entity.track.duration)
            });
            (urn.clone(), keys)
        })
        .collect();
    rows.sort_by(|(_, a), (_, b)| match (a, b) {
        (Some((artist_a, title_a, duration_a)), Some((artist_b, title_b, duration_b))) => {
            let primary = match (artist_a, artist_b) {
                (Some(a), Some(b)) => cmp_folded(a, b),
                _ if sort == TrackSort::Duration => duration_a.cmp(duration_b),
                _ => Ordering::Equal,
            };
            primary.then_with(|| cmp_folded(title_a, title_b))
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    });
    for (slot, (urn, _)) in urns.iter_mut().zip(rows) {
        *slot = urn;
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

fn cmp_folded(mut a: &str, mut b: &str) -> Ordering {
    while !a.is_empty() && !b.is_empty() {
        let first = a.as_bytes()[0];
        let second = b.as_bytes()[0];
        if first.is_ascii_digit() && second.is_ascii_digit() {
            let (left, rest_a) = split_number(a);
            let (right, rest_b) = split_number(b);
            let order = cmp_digits(left, right);
            if order != Ordering::Equal {
                return order;
            }
            a = rest_a;
            b = rest_b;
        } else {
            let mut left = a.chars();
            let mut right = b.chars();
            let order = left.next().cmp(&right.next());
            if order != Ordering::Equal {
                return order;
            }
            a = left.as_str();
            b = right.as_str();
        }
    }
    a.len().cmp(&b.len())
}

fn split_number(value: &str) -> (&str, &str) {
    value.split_at(value.bytes().take_while(u8::is_ascii_digit).count())
}

fn fold_base(text: &str) -> String {
    text.nfkd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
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
mod tests;
