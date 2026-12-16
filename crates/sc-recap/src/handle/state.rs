use std::time::{Duration, Instant};

use chrono::DateTime;
use sc_api::ApiError;
use sc_app::App;

use crate::acts::build_acts;
use crate::model::{RecapData, RecapState, RecapStatus, RecapWindowStatus};

const MIN_RESYNC_SECS: u64 = 60;
const MAX_RESYNC_SECS: u64 = 6 * 3600;
const BOUNDARY_MARGIN_SECS: u64 = 2;

pub(super) fn apply_window(prev: RecapState, window: RecapWindowStatus) -> RecapState {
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

pub(super) fn closed_state(window: Option<RecapWindowStatus>) -> RecapState {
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

pub(super) fn state_from_data(data: RecapData) -> RecapState {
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

pub(super) fn close_deadline(window: &RecapWindowStatus) -> Option<Instant> {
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

pub(super) fn resync_delay(window: &RecapWindowStatus) -> Duration {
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

pub(super) fn is_recap_closed(err: &ApiError) -> bool {
    err.status() == Some(403) && err.body().contains("recap_closed")
}

pub(super) fn current_user_urn(app: &App) -> Option<String> {
    let slice = app.store().get(sc_auth::SLICE_KEY)?;
    slice
        .value
        .get("user")?
        .get("urn")?
        .as_str()
        .map(str::to_owned)
}
