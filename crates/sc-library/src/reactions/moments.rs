use std::collections::BTreeMap;
use std::time::Duration;

use sc_api::Call;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use tokio::time::Instant;
use ts_rs::TS;

use crate::keys::segment;
use crate::library::{Library, now_ms};
use crate::reactions::remote;

pub const MOMENTS_FAMILY: &str = "moments:";

const WINDOW: u32 = 40;
const MAX_WINDOWS: u32 = 6;
const FRESH_MS: u64 = 120_000;
const READ_FRESH: Duration = Duration::from_secs(120);
const VALUES_FRESH: Duration = Duration::from_secs(60 * 60);

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ValueCount {
    #[serde(alias = "valueUrn")]
    pub value_urn: String,
    pub count: u32,
    #[serde(default)]
    pub emoji: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct Moment {
    pub second: u32,
    pub total: u32,
    pub counts: Vec<ValueCount>,
    pub own: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct Moments {
    pub moments: Vec<Moment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ReactionValue {
    #[serde(alias = "valueUrn")]
    pub value_urn: String,
    pub emoji: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Marked {
    pub moment: Moment,
    pub touched_at: u64,
}

pub(crate) type TrackMoments = BTreeMap<u32, Marked>;

#[derive(Deserialize)]
struct MomentsReply {
    moments: Vec<Moment>,
}

impl Library {
    pub async fn moments_read(&self, track: &str, duration_ms: u64, at: u32) {
        if duration_ms == 0 || !remote(track) || self.talk().reads_off() {
            return;
        }
        let last = (duration_ms / 1000) as u32;
        let total = last / WINDOW + 1;
        let windows: Vec<u32> = {
            let mut talk = self.talk();
            talk.use_track(track);
            windows_around(at / WINDOW, total)
                .into_iter()
                .filter(|window| talk.claim_read(track, &format!("{track}@{window}"), READ_FRESH))
                .collect()
        };
        for (at, window) in windows.iter().enumerate() {
            let first = window * WINDOW;
            let seconds: Vec<String> = (first..=last.min(first + WINDOW - 1))
                .map(|second| second.to_string())
                .collect();
            let path = format!(
                "/tracks/{}/reactions?seconds={}",
                segment(track),
                seconds.join(",")
            );
            match self.0.api.call::<MomentsReply>(Call::get(path)).await {
                Ok(reply) => {
                    let mut talk = self.talk();
                    seed(talk.moments_of(track), reply.moments, now_ms());
                    self.publish_moments(&talk, track);
                }
                Err(error) => {
                    let mut talk = self.talk();
                    for window in &windows[at..] {
                        talk.drop_read(&format!("{track}@{window}"));
                    }
                    drop(talk);
                    self.refused(&error, false);
                    return;
                }
            }
        }
    }

    pub async fn react(&self, track: &str, second: u32, value: &str) -> bool {
        if !remote(track) {
            return false;
        }
        let before = {
            let mut talk = self.talk();
            talk.use_track(track);
            let known = talk.moments_of(track);
            let before = known.get(&second).cloned();
            let removing = before
                .as_ref()
                .is_some_and(|marked| marked.moment.own.as_deref() == Some(value));
            set_own(known, second, (!removing).then_some(value), now_ms());
            self.publish_moments(&talk, track);
            before
        };
        let removing = before
            .as_ref()
            .is_some_and(|marked| marked.moment.own.as_deref() == Some(value));
        let path = format!(
            "/tracks/{}/reactions/{second}?valueUrn={}",
            segment(track),
            segment(value)
        );
        let call = if removing {
            Call::delete(path)
        } else {
            Call::put(path)
        };
        match self.0.api.call::<IgnoredAny>(call).await {
            Ok(_) => true,
            Err(error) => {
                tracing::warn!("[Library] moment reaction failed, rolling back: {error}");
                let mut talk = self.talk();
                restore(talk.moments_of(track), second, before);
                self.publish_moments(&talk, track);
                drop(talk);
                self.refused(&error, true);
                false
            }
        }
    }

    pub async fn reaction_values(&self) -> Vec<ReactionValue> {
        if let Some((at, values)) = &self.talk().values
            && at.elapsed() < VALUES_FRESH
        {
            return values.clone();
        }
        let call = Call::get("/tracks/reactions/values");
        match self.0.api.call::<Vec<ReactionValue>>(call).await {
            Ok(values) => {
                self.talk().values = Some((Instant::now(), values.clone()));
                values
            }
            Err(error) => {
                tracing::debug!("[Library] reaction values failed: {error}");
                Vec::new()
            }
        }
    }

    fn publish_moments(&self, talk: &crate::reactions::talk::Talk, track: &str) {
        let known = talk
            .values
            .as_ref()
            .map_or(&[][..], |(_, values)| &values[..]);
        let moments: Vec<Moment> = talk
            .moments
            .get(track)
            .into_iter()
            .flat_map(|moments| moments.values())
            .map(|marked| {
                let mut moment = marked.moment.clone();
                for count in &mut moment.counts {
                    count.emoji = emoji_of(&count.value_urn, known);
                }
                moment
            })
            .collect();
        if moments.is_empty() {
            self.0.moments.remove(track);
            return;
        }
        let view = Moments { moments };
        if self
            .0
            .moments
            .read(track, |old| *old != view)
            .unwrap_or(true)
        {
            self.0.moments.set(track, view);
        }
    }
}

fn windows_around(at: u32, total: u32) -> Vec<u32> {
    let count = total.min(MAX_WINDOWS);
    let from = at.saturating_sub(2).min(total - count);
    (from..from + count).collect()
}

pub(crate) fn seed(known: &mut TrackMoments, readings: Vec<Moment>, now: u64) {
    for reading in readings {
        let fresh = known
            .get(&reading.second)
            .is_some_and(|marked| now.saturating_sub(marked.touched_at) < FRESH_MS);
        if fresh {
            continue;
        }
        if reading.total == 0 && reading.own.is_none() {
            known.remove(&reading.second);
            continue;
        }
        known.insert(
            reading.second,
            Marked {
                moment: reading,
                touched_at: 0,
            },
        );
    }
}

pub(crate) fn set_own(known: &mut TrackMoments, second: u32, value: Option<&str>, now: u64) {
    let before = known.get(&second);
    let mut counts = before.map_or_else(Vec::new, |marked| marked.moment.counts.clone());
    if let Some(own) = before.and_then(|marked| marked.moment.own.clone()) {
        counts = counted(counts, &own, -1);
    }
    if let Some(value) = value {
        counts = counted(counts, value, 1);
    }
    let total = counts.iter().map(|entry| entry.count).sum();
    known.insert(
        second,
        Marked {
            moment: Moment {
                second,
                total,
                counts,
                own: value.map(str::to_owned),
            },
            touched_at: now,
        },
    );
}

pub(crate) fn restore(known: &mut TrackMoments, second: u32, before: Option<Marked>) {
    match before {
        Some(marked) => known.insert(second, marked),
        None => known.remove(&second),
    };
}

fn counted(counts: Vec<ValueCount>, value: &str, step: i64) -> Vec<ValueCount> {
    let mut counts = counts;
    match counts.iter_mut().find(|entry| entry.value_urn == value) {
        Some(entry) => entry.count = (i64::from(entry.count) + step).max(0) as u32,
        None => counts.push(ValueCount {
            value_urn: value.to_string(),
            count: step.max(0) as u32,
            emoji: String::new(),
        }),
    }
    counts.retain(|entry| entry.count > 0);
    counts.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.value_urn.cmp(&b.value_urn))
    });
    counts
}

pub fn emoji_of(value_urn: &str, known: &[ReactionValue]) -> String {
    if let Some(hit) = known.iter().find(|value| value.value_urn == value_urn) {
        return hit.emoji.clone();
    }
    let codes = value_urn.rsplit(':').next().unwrap_or_default();
    codes
        .split('-')
        .map(|code| u32::from_str_radix(code, 16).ok().and_then(char::from_u32))
        .collect::<Option<String>>()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRE: &str = "sc:interactiontypevalue:1f525";
    const CLAP: &str = "sc:interactiontypevalue:1f44f";

    fn reading(second: u32, total: u32, counts: &[(&str, u32)], own: Option<&str>) -> Moment {
        Moment {
            second,
            total,
            counts: counts
                .iter()
                .map(|(value, count)| ValueCount {
                    value_urn: value.to_string(),
                    count: *count,
                    emoji: String::new(),
                })
                .collect(),
            own: own.map(str::to_owned),
        }
    }

    fn counts(known: &TrackMoments, second: u32) -> Vec<(String, u32)> {
        known[&second]
            .moment
            .counts
            .iter()
            .map(|entry| (entry.value_urn.clone(), entry.count))
            .collect()
    }

    #[test]
    fn a_reaction_adds_one_to_its_value_and_the_second_becomes_own() {
        let mut known = TrackMoments::new();
        seed(&mut known, vec![reading(5, 2, &[(FIRE, 2)], None)], 0);
        set_own(&mut known, 5, Some(FIRE), 1_000);
        assert_eq!(known[&5].moment.own.as_deref(), Some(FIRE));
        assert_eq!(known[&5].moment.total, 3);
        assert_eq!(counts(&known, 5), vec![(FIRE.to_string(), 3)]);
    }

    #[test]
    fn switching_moves_the_count_to_the_new_value() {
        let mut known = TrackMoments::new();
        seed(&mut known, vec![reading(5, 1, &[(FIRE, 1)], Some(FIRE))], 0);
        set_own(&mut known, 5, Some(CLAP), 1_000);
        assert_eq!(known[&5].moment.own.as_deref(), Some(CLAP));
        assert_eq!(counts(&known, 5), vec![(CLAP.to_string(), 1)]);
    }

    #[test]
    fn removing_the_only_reaction_leaves_an_empty_moment() {
        let mut known = TrackMoments::new();
        set_own(&mut known, 9, Some(FIRE), 1_000);
        set_own(&mut known, 9, None, 2_000);
        assert_eq!(known[&9].moment.total, 0);
        assert_eq!(known[&9].moment.own, None);
    }

    #[test]
    fn restore_brings_back_the_moment_before_the_change() {
        let mut known = TrackMoments::new();
        let before = known.get(&3).cloned();
        set_own(&mut known, 3, Some(FIRE), 1_000);
        restore(&mut known, 3, before);
        assert!(!known.contains_key(&3));
    }

    #[test]
    fn a_reading_does_not_overwrite_a_fresh_local_change() {
        let mut known = TrackMoments::new();
        set_own(&mut known, 5, Some(FIRE), 1_000);
        seed(&mut known, vec![reading(5, 0, &[], None)], 10_000);
        assert_eq!(known[&5].moment.own.as_deref(), Some(FIRE));
        seed(&mut known, vec![reading(5, 0, &[], None)], 200_000);
        assert!(!known.contains_key(&5));
    }

    #[test]
    fn an_emoji_comes_from_the_known_values_or_from_the_urn() {
        let known = [ReactionValue {
            value_urn: FIRE.to_string(),
            emoji: "X".to_string(),
        }];
        assert_eq!(emoji_of(FIRE, &known), "X");
        assert_eq!(emoji_of(FIRE, &[]), "\u{1F525}");
        assert_eq!(emoji_of("sc:interactiontypevalue:nope", &[]), "");
    }

    #[test]
    fn windows_stay_inside_the_track() {
        assert_eq!(windows_around(0, 3), vec![0, 1, 2]);
        assert_eq!(windows_around(9, 20), vec![7, 8, 9, 10, 11, 12]);
        assert_eq!(windows_around(19, 20), vec![14, 15, 16, 17, 18, 19]);
    }
}
