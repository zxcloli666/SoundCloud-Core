use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use sc_api::{Api, ApiError, Call};
use sc_app::{App, Slice};
use tracing::warn;

use crate::acts::build_acts;
use crate::model::{
    RecapData, RecapState, RecapStatus, RecapTwinVisibilityArgs, RecapTwinVisibilityResponse,
    RecapWindowStatus,
};

pub const RECAP_MIN_PLAYS: u32 = 20;

const RECAP_TIMEOUT: Duration = Duration::from_secs(30);
const STATUS_TIMEOUT: Duration = Duration::from_secs(10);
const MIN_RESYNC_SECS: u64 = 60;
const MAX_RESYNC_SECS: u64 = 6 * 3600;
const ERROR_RETRY_SECS: u64 = 5 * 60;
const BOUNDARY_MARGIN_SECS: u64 = 2;

pub fn local_utc_offset_min() -> i32 {
    (Local::now().offset().local_minus_utc() / 60).clamp(-720, 840)
}

#[derive(Clone)]
pub struct RecapHandle {
    inner: Arc<Inner>,
}

struct Inner {
    api: Api,
    slice: Slice<RecapState>,
    utc_offset: Arc<dyn Fn() -> i32 + Send + Sync>,
    cache: Mutex<CacheState>,
}

#[derive(Default)]
struct CacheState {
    user_urn: Option<String>,
    by_year: HashMap<i32, RecapData>,
    window: Option<RecapWindowStatus>,
    window_deadline: Option<Instant>,
    generation: u64,
}

impl RecapHandle {
    pub(crate) fn new(
        api: Api,
        slice: Slice<RecapState>,
        utc_offset: Arc<dyn Fn() -> i32 + Send + Sync>,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                api,
                slice,
                utc_offset,
                cache: Mutex::new(CacheState::default()),
            }),
        }
    }

    pub fn window_year(&self) -> Option<i32> {
        self.inner.slice.get().window_year
    }

    pub fn utc_offset_min(&self) -> i32 {
        (self.inner.utc_offset)().clamp(-720, 840)
    }

    pub fn state(&self) -> RecapState {
        self.inner.slice.get()
    }

    pub fn clear(&self) {
        {
            let mut guard = self.inner.cache.lock().unwrap_or_else(|e| e.into_inner());
            guard.user_urn = None;
            guard.by_year.clear();
            guard.window = None;
            guard.window_deadline = None;
            guard.generation = guard.generation.wrapping_add(1);
        }
        self.inner.slice.set(RecapState::default());
    }

    pub async fn refresh_window(&self, app: &App) -> Option<Duration> {
        let user_urn = current_user_urn(app);
        if user_urn.is_none() {
            self.clear();
            return None;
        }

        let generation = {
            let mut guard = self.inner.cache.lock().unwrap_or_else(|e| e.into_inner());
            if guard.user_urn != user_urn {
                guard.user_urn = user_urn;
                guard.by_year.clear();
                guard.window = None;
                guard.window_deadline = None;
                guard.generation = guard.generation.wrapping_add(1);
            }
            guard.generation
        };

        let call = Call::get("/history/recap/status")
            .silent(&[401, 403])
            .timeout(STATUS_TIMEOUT);

        match self.inner.api.call::<RecapWindowStatus>(call).await {
            Ok(window) => {
                let next_delay = resync_delay(&window);
                let deadline = close_deadline(&window);
                {
                    let mut guard = self.inner.cache.lock().unwrap_or_else(|e| e.into_inner());
                    if guard.generation != generation {
                        return Some(next_delay);
                    }
                    if !window.open {
                        guard.by_year.clear();
                    }
                    guard.window = Some(window.clone());
                    guard.window_deadline = deadline;
                }
                let prev = self.inner.slice.get();
                let next = apply_window(prev, window);
                self.inner.slice.set(next);
                Some(next_delay)
            }
            Err(err) => {
                warn!(error = %err, "recap window status failed");
                Some(Duration::from_secs(ERROR_RETRY_SECS))
            }
        }
    }

    pub async fn load(&self, app: &App, requested_year: Option<i32>, force: bool) -> RecapState {
        let utc_offset_min = self.utc_offset_min();
        let user_urn = current_user_urn(app);

        let generation = {
            let mut guard = self.inner.cache.lock().unwrap_or_else(|e| e.into_inner());
            if guard.user_urn != user_urn {
                guard.user_urn = user_urn.clone();
                guard.by_year.clear();
                guard.window = None;
                guard.window_deadline = None;
                guard.generation = guard.generation.wrapping_add(1);
            }
            let deadline_valid = guard
                .window_deadline
                .is_some_and(|deadline| Instant::now() < deadline);
            let known_active_year = guard
                .window
                .as_ref()
                .filter(|w| w.open)
                .and_then(|w| w.active_year);
            let cache_year = requested_year.or(known_active_year);
            if !force
                && deadline_valid
                && let Some(year) = cache_year
                && let Some(cached) = guard.by_year.get(&year).cloned()
            {
                let next = state_from_data(cached);
                self.inner.slice.set(next.clone());
                return next;
            }
            guard.generation
        };

        let existing = self.inner.slice.get();
        let loading = RecapState {
            status: RecapStatus::Loading,
            window: existing.window,
            window_year: existing.window_year,
            selected_year: requested_year
                .or(existing.selected_year)
                .or(existing.window_year),
            available_years: existing.available_years,
            acts: existing.acts,
            data: existing.data,
            error: None,
        };
        self.inner.slice.set(loading);

        let mut call = Call::get("/history/recap")
            .query("utcOffset", utc_offset_min)
            .silent(&[403])
            .timeout(RECAP_TIMEOUT);
        if let Some(year) = requested_year {
            call = call.query("year", year);
        }

        match self.inner.api.call::<RecapData>(call).await {
            Ok(data) => {
                let deadline = close_deadline(&data.window);
                let next = state_from_data(data.clone());
                let mut guard = self.inner.cache.lock().unwrap_or_else(|e| e.into_inner());
                if guard.generation != generation {
                    return self.inner.slice.get();
                }
                guard.window = Some(data.window.clone());
                guard.window_deadline = deadline;
                guard.by_year.insert(data.year, data);
                drop(guard);
                self.inner.slice.set(next.clone());
                next
            }
            Err(err) if is_recap_closed(&err) => {
                let closed_window = {
                    let mut guard = self.inner.cache.lock().unwrap_or_else(|e| e.into_inner());
                    if guard.generation != generation {
                        return self.inner.slice.get();
                    }
                    guard.by_year.clear();
                    guard.window_deadline = None;
                    let updated = guard.window.clone().map(|mut w| {
                        w.open = false;
                        w.active_year = None;
                        w
                    });
                    guard.window = updated.clone();
                    updated
                };
                let closed = closed_state(closed_window);
                self.inner.slice.set(closed.clone());
                closed
            }
            Err(err) => {
                warn!(error = %err, year = ?requested_year, "recap load failed");
                let guard = self.inner.cache.lock().unwrap_or_else(|e| e.into_inner());
                if guard.generation != generation {
                    return self.inner.slice.get();
                }
                drop(guard);
                let prev = self.inner.slice.get();
                let failed = RecapState {
                    status: RecapStatus::Error,
                    window: prev.window,
                    window_year: prev.window_year,
                    selected_year: requested_year.or(prev.selected_year),
                    available_years: prev.available_years,
                    acts: Vec::new(),
                    data: None,
                    error: Some(err.to_string()),
                };
                self.inner.slice.set(failed.clone());
                failed
            }
        }
    }

    pub async fn set_twin_visibility(&self, visible: bool) -> Result<bool, ApiError> {
        let body = RecapTwinVisibilityArgs { visible };
        let call = Call::post("/history/recap/twin-visibility")
            .json(&body)
            .timeout(STATUS_TIMEOUT);
        let resp = self
            .inner
            .api
            .call::<RecapTwinVisibilityResponse>(call)
            .await?;

        {
            let mut guard = self.inner.cache.lock().unwrap_or_else(|e| e.into_inner());
            for cached in guard.by_year.values_mut() {
                cached.twin_visible = resp.visible;
                if let Some(twin) = cached.sound_twin.as_mut() {
                    twin.self_visible = resp.visible;
                }
            }
        }

        let mut next = self.inner.slice.get();
        if let Some(data) = next.data.as_mut() {
            data.twin_visible = resp.visible;
            if let Some(twin) = data.sound_twin.as_mut() {
                twin.self_visible = resp.visible;
            }
            self.inner.slice.set(next);
        }

        Ok(resp.visible)
    }
}

fn apply_window(prev: RecapState, window: RecapWindowStatus) -> RecapState {
    let active_year = window.open.then_some(()).and(window.active_year);
    if !window.open || active_year.is_none() {
        return closed_state(Some(window));
    }
    let still_valid = prev
        .selected_year
        .zip(active_year)
        .is_some_and(|(sel, active)| sel <= active);
    if still_valid && prev.data.is_some() {
        RecapState {
            window: Some(window),
            window_year: active_year,
            ..prev
        }
    } else {
        let status = match prev.status {
            RecapStatus::Closed | RecapStatus::Error => RecapStatus::Idle,
            other => other,
        };
        RecapState {
            status,
            window: Some(window),
            window_year: active_year,
            selected_year: active_year,
            available_years: prev.available_years,
            acts: prev.acts,
            data: prev.data,
            error: None,
        }
    }
}

fn closed_state(window: Option<RecapWindowStatus>) -> RecapState {
    RecapState {
        status: RecapStatus::Closed,
        window,
        window_year: None,
        selected_year: None,
        available_years: Vec::new(),
        acts: Vec::new(),
        data: None,
        error: None,
    }
}

fn state_from_data(data: RecapData) -> RecapState {
    let acts = build_acts(&data);
    let status = if data.ready {
        RecapStatus::Ready
    } else {
        RecapStatus::Insufficient
    };
    let window_year = data
        .window
        .open
        .then_some(())
        .and(data.window.active_year)
        .or(Some(data.year));
    RecapState {
        status,
        window: Some(data.window.clone()),
        window_year,
        selected_year: Some(data.year),
        available_years: data.available_years.clone(),
        acts,
        data: Some(data),
        error: None,
    }
}

fn close_deadline(window: &RecapWindowStatus) -> Option<Instant> {
    if !window.open {
        return None;
    }
    let now = DateTime::parse_from_rfc3339(&window.server_time).ok()?;
    let closes = DateTime::parse_from_rfc3339(&window.closes_at).ok()?;
    let remaining = (closes - now).num_seconds();
    if remaining <= 0 {
        return None;
    }
    Some(Instant::now() + Duration::from_secs(remaining as u64))
}

fn resync_delay(window: &RecapWindowStatus) -> Duration {
    let target = if window.open {
        &window.closes_at
    } else {
        &window.opens_at
    };
    let remaining = DateTime::parse_from_rfc3339(&window.server_time)
        .ok()
        .zip(DateTime::parse_from_rfc3339(target).ok())
        .map(|(now, boundary)| (boundary - now).num_seconds());
    let secs = match remaining {
        Some(diff) if diff > 0 => (diff as u64)
            .saturating_add(BOUNDARY_MARGIN_SECS)
            .clamp(MIN_RESYNC_SECS, MAX_RESYNC_SECS),
        _ => MIN_RESYNC_SECS,
    };
    Duration::from_secs(secs)
}

fn is_recap_closed(err: &ApiError) -> bool {
    err.status() == Some(403) && err.body().contains("recap_closed")
}

fn current_user_urn(app: &App) -> Option<String> {
    let slice = app.store().get(sc_auth::SLICE_KEY)?;
    slice
        .value
        .get("user")?
        .get("urn")?
        .as_str()
        .map(str::to_owned)
}
