mod state;

use std::time::Duration;

use sc_api::Call;
use sc_model::Track;
use sc_rpc::RpcError;
use tokio::time::Instant;

pub(crate) use self::state::Find;
use self::state::{Cached, Phase};
use crate::lyrics::{Lyrics, State};
use crate::wire::{Candidate, Candidates};

const CACHE_CAP: usize = 12;
const SEARCH_BUDGET: Duration = Duration::from_secs(30);

impl Lyrics {
    pub fn find_open(&self, urn: &str) {
        let track = self.track_of(urn);
        let query = track.as_ref().map(default_query).unwrap_or_default();
        let duration_ms = track.map_or(0, |track| track.duration);
        {
            let mut state = self.state();
            state.find.stop();
            state.find = Find {
                urn: Some(urn.to_owned()),
                query: query.clone(),
                duration_ms,
                seq: state.find.seq,
                cache: std::mem::take(&mut state.find.cache),
                ..Find::default()
            };
        }
        self.settle_term();
    }

    pub fn find_type(&self, query: &str) {
        let mut state = self.state();
        if state.find.urn.is_none() {
            return;
        }
        if let Some(task) = state.find.debounce.take() {
            task.abort();
        }
        state.find.query = query.to_owned();
        let weak = self.weak();
        let wait = self.0.timing.find_debounce;
        let task = self.0.runtime.spawn(async move {
            tokio::time::sleep(wait).await;
            if let Some(inner) = weak.upgrade() {
                Lyrics(inner).settle_term();
            }
        });
        state.find.debounce = Some(task.abort_handle());
        self.publish_find(&mut state);
    }

    pub fn find_retry(&self) {
        let mut state = self.state();
        if state.find.phase == Phase::Failed {
            self.search(&mut state, true);
        }
    }

    pub fn find_close(&self) {
        let mut state = self.state();
        state.find.stop();
        state.find.urn = None;
        state.find.query.clear();
        state.find.term.clear();
        state.find.candidates.clear();
        state.find.phase = Phase::Idle;
        self.publish_find(&mut state);
    }

    pub fn find_use(&self, lrclib_id: i64) -> Result<bool, RpcError> {
        let (urn, input) = {
            let state = self.state();
            let Some(urn) = state.find.urn.clone() else {
                return Ok(false);
            };
            let current = self.current_lrclib(&state, &urn);
            let Some(input) = state
                .find
                .picks()
                .into_iter()
                .find(|pick| pick.candidate.lrclib_id == lrclib_id)
                .map(|pick| pick.input)
            else {
                return Ok(false);
            };
            if current == Some(lrclib_id) {
                return Ok(false);
            }
            (urn, input)
        };
        self.save_own(&urn, input)?;
        Ok(true)
    }

    fn settle_term(&self) {
        let mut state = self.state();
        state.find.debounce = None;
        let term = state.find.query.trim().to_owned();
        if term == state.find.term && state.find.phase != Phase::Idle {
            return;
        }
        state.find.term = term;
        self.search(&mut state, false);
    }

    fn search(&self, state: &mut State, fresh: bool) {
        let find = &mut state.find;
        find.seq += 1;
        let seq = find.seq;
        if find.term.is_empty() {
            find.candidates.clear();
            find.phase = Phase::Idle;
            self.publish_find(state);
            return;
        }
        let known = find.cache.iter().find(|cached| {
            cached.term == find.term
                && cached.duration_ms == find.duration_ms
                && cached.at.elapsed() < self.0.timing.find_fresh
        });
        if let Some(cached) = known.filter(|_| !fresh) {
            find.candidates = cached.candidates.clone();
            find.phase = Phase::Done;
            self.publish_find(state);
            return;
        }
        find.phase = Phase::Searching;
        let term = find.term.clone();
        let duration_ms = find.duration_ms;
        self.publish_find(state);
        let weak = self.weak();
        let api = self.0.api.clone();
        self.0.runtime.spawn(async move {
            let result = fetch_candidates(&api, &term, duration_ms).await;
            if let Some(inner) = weak.upgrade() {
                Lyrics(inner).found(seq, term, duration_ms, result);
            }
        });
    }

    fn found(
        &self,
        seq: u64,
        term: String,
        duration_ms: u32,
        result: Result<Vec<Candidate>, String>,
    ) {
        let mut state = self.state();
        let find = &mut state.find;
        if find.seq != seq {
            return;
        }
        match result {
            Ok(candidates) => {
                find.cache
                    .retain(|cached| !(cached.term == term && cached.duration_ms == duration_ms));
                find.cache.push(Cached {
                    term,
                    duration_ms,
                    at: Instant::now(),
                    candidates: candidates.clone(),
                });
                let extra = find.cache.len().saturating_sub(CACHE_CAP);
                find.cache.drain(..extra);
                find.candidates = candidates;
                find.phase = Phase::Done;
            }
            Err(error) => {
                tracing::warn!(%error, "[Lyrics] candidates search failed");
                find.phase = Phase::Failed;
            }
        }
        self.publish_find(&mut state);
    }

    pub(crate) fn publish_find(&self, state: &mut State) {
        let current = state
            .find
            .urn
            .as_deref()
            .and_then(|urn| self.current_lrclib(state, urn));
        let view = state.find.view(current);
        if self.0.find.read(|known| *known != view) {
            self.0.find.set(view);
        }
    }

    fn current_lrclib(&self, state: &State, urn: &str) -> Option<i64> {
        let content = state.slots.get(urn)?.content.as_ref()?;
        content.own.then_some(content.lrclib_id).flatten()
    }

    fn track_of(&self, urn: &str) -> Option<Track> {
        if let Some(track) = self.0.player.current().filter(|track| track.urn == urn) {
            return Some(Track::clone(&track));
        }
        let slice = self.0.store.get(&format!("track:{urn}"))?;
        serde_json::from_value(serde_json::Value::clone(&slice.value)).ok()
    }
}

async fn fetch_candidates(
    api: &sc_api::Api,
    term: &str,
    duration_ms: u32,
) -> Result<Vec<Candidate>, String> {
    let mut call = Call::get("/lyrics/candidates")
        .query("q", term)
        .quiet()
        .timeout(SEARCH_BUDGET);
    if duration_ms > 0 {
        call = call.query("duration", duration_ms);
    }
    api.call::<Candidates>(call)
        .await
        .map(|reply| reply.candidates)
        .map_err(|error| error.to_string())
}

fn default_query(track: &Track) -> String {
    let display = sc_model::display::track_display(track);
    let artist = if display.artist_line.is_empty() {
        track.user.username.as_str()
    } else {
        display.artist_line.as_str()
    };
    format!("{artist} {}", display.title).trim().to_owned()
}
