use tokio::task::AbortHandle;
use tokio::time::Instant;

use crate::own::OwnInput;
use crate::own_text::{check, length_label, preview, strip_word_tags};
use crate::view::{FindPick, FindView};
use crate::wire::Candidate;

const PREVIEW_LINES: usize = 4;
const MATCH_SECONDS: f64 = 3.0;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    #[default]
    Idle,
    Searching,
    Done,
    Failed,
}

pub(super) struct Cached {
    pub term: String,
    pub duration_ms: u32,
    pub at: Instant,
    pub candidates: Vec<Candidate>,
}

#[derive(Default)]
pub(crate) struct Find {
    pub urn: Option<String>,
    pub(super) query: String,
    pub(super) term: String,
    pub(super) duration_ms: u32,
    pub(super) seq: u64,
    pub(super) phase: Phase,
    pub(super) candidates: Vec<Candidate>,
    pub(super) debounce: Option<AbortHandle>,
    pub(super) cache: Vec<Cached>,
}

pub(super) struct Pick<'a> {
    pub candidate: &'a Candidate,
    pub input: OwnInput,
    pub synced: bool,
    pub preview: Vec<String>,
}

fn pick(candidate: &Candidate) -> Option<Pick<'_>> {
    let words = candidate
        .synced_words
        .as_deref()
        .filter(|text| check(text).can_save);
    let synced = candidate
        .synced_lrc
        .as_deref()
        .filter(|lrc| check(lrc).can_save);
    let plain = candidate
        .plain_text
        .as_deref()
        .filter(|text| !text.trim().is_empty());
    if synced.is_none() && words.is_none() && plain.is_none() {
        return None;
    }
    let synced_lrc = synced
        .map(str::to_owned)
        .or_else(|| words.map(strip_word_tags));
    let synced_words = words
        .filter(|w| {
            synced_lrc
                .as_deref()
                .is_some_and(|l| strip_word_tags(w) == l)
        })
        .map(str::to_owned);
    Some(Pick {
        candidate,
        input: OwnInput {
            plain_text: plain.map(str::to_owned),
            synced_lrc: synced_lrc.clone(),
            synced_words,
            lrclib_id: Some(candidate.lrclib_id),
        },
        synced: synced_lrc.is_some(),
        preview: preview(synced_lrc.as_deref(), plain, PREVIEW_LINES),
    })
}

impl Find {
    pub(super) fn picks(&self) -> Vec<Pick<'_>> {
        if self.term.is_empty() {
            return Vec::new();
        }
        self.candidates.iter().filter_map(pick).collect()
    }

    pub(super) fn view(&self, current: Option<i64>) -> FindView {
        let picks = self.picks();
        let searching = !self.term.is_empty() && self.phase == Phase::Searching;
        let track_seconds = f64::from(self.duration_ms) / 1000.0;
        let shown: Vec<FindPick> = picks
            .iter()
            .map(|pick| {
                let candidate = pick.candidate;
                FindPick {
                    lrclib_id: candidate.lrclib_id,
                    artist: candidate.artist.clone(),
                    title: candidate.title.clone(),
                    album: candidate.album.clone(),
                    length: length_label(candidate.duration_sec),
                    same_length: candidate.duration_sec.is_some_and(|seconds| {
                        track_seconds > 0.0 && (seconds - track_seconds).abs() <= MATCH_SECONDS
                    }),
                    synced: pick.synced,
                    preview: pick.preview.clone(),
                    current: current == Some(candidate.lrclib_id),
                }
            })
            .collect();
        FindView {
            urn: self.urn.clone(),
            query: self.query.clone(),
            loading: searching && shown.is_empty(),
            searching,
            failed: !self.term.is_empty() && self.phase == Phase::Failed,
            empty: !self.term.is_empty() && self.phase == Phase::Done && shown.is_empty(),
            picks: shown,
        }
    }

    pub(crate) fn stop(&mut self) {
        if let Some(task) = self.debounce.take() {
            task.abort();
        }
        self.seq += 1;
    }
}
