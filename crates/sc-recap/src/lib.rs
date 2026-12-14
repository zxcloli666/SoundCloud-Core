mod acts;
mod handle;
mod model;
mod rpc;

#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use sc_api::Api;
use sc_app::{App, Builder, Change};

pub use acts::build_acts;
pub use handle::{RECAP_MIN_PLAYS, RecapHandle, local_utc_offset_min};
pub use model::{
    RecapActKind, RecapArchetype, RecapArtist, RecapBadge, RecapBingeDay, RecapCalendarDay,
    RecapCountryBucket, RecapData, RecapDatedTrack, RecapDayNightContrast, RecapDecadeBucket,
    RecapDesktopCrown, RecapDropTrap, RecapEra, RecapGalaxyPoint, RecapGeography, RecapHighlight,
    RecapInsights, RecapLanguageBucket, RecapLoadArgs, RecapLoveAtFirstPlay, RecapLyricLine,
    RecapMarathon, RecapMilestoneTrack, RecapPrevYear, RecapQuiz, RecapQuizArtistOption,
    RecapQuizTrackOption, RecapRareGem, RecapRecordDay, RecapRepeatStreak, RecapRhythm,
    RecapSecretObsession, RecapSkipReflex, RecapSonicAxis, RecapSonicCluster, RecapSonicDna,
    RecapSonicOpposites, RecapSonicPivot, RecapSoundTwin, RecapState, RecapStatus, RecapStreak,
    RecapTimeMachine, RecapTotals, RecapTrack, RecapTrackRef, RecapTwinVisibilityArgs,
    RecapTwinVisibilityResponse, RecapUnderground, RecapUntouchableTrack, RecapWindowStatus,
};

pub const SLICE_KEY: &str = "recap.state";

#[derive(Clone)]
pub struct RecapDeps {
    pub api: Api,
}

pub fn register(app: &mut Builder, deps: RecapDeps) -> RecapHandle {
    register_with_offset(app, deps, Arc::new(local_utc_offset_min))
}

pub fn register_with_offset(
    app: &mut Builder,
    deps: RecapDeps,
    utc_offset: Arc<dyn Fn() -> i32 + Send + Sync>,
) -> RecapHandle {
    let slice = app.slice(SLICE_KEY, RecapState::default());
    let handle = RecapHandle::new(deps.api, slice, utc_offset);
    app.provide(handle.clone());
    rpc::register_methods(app);
    handle
}

pub fn bind(app: &App) {
    let app_clone = app.clone();
    let mut rx = app.store().bus().subscribe();
    tokio::spawn(async move {
        let mut last_user = read_user_urn(&app_clone);
        let mut next_sync = if last_user.is_some() {
            app_clone
                .state::<RecapHandle>()
                .refresh_window(&app_clone)
                .await
        } else {
            None
        };

        loop {
            match next_sync {
                Some(delay) => {
                    tokio::select! {
                        recv = rx.recv() => {
                            let Ok(change) = recv else { break };
                            if handle_auth_change(&app_clone, change, &mut last_user, &mut next_sync).await {
                                continue;
                            }
                        }
                        () = tokio::time::sleep(delay) => {
                            next_sync = if last_user.is_some() {
                                app_clone.state::<RecapHandle>().refresh_window(&app_clone).await
                            } else {
                                None
                            };
                        }
                    }
                }
                None => {
                    let Ok(change) = rx.recv().await else { break };
                    let _ = handle_auth_change(&app_clone, change, &mut last_user, &mut next_sync)
                        .await;
                }
            }
        }
    });
}

async fn handle_auth_change(
    app: &App,
    change: Change,
    last_user: &mut Option<String>,
    next_sync: &mut Option<Duration>,
) -> bool {
    let Change::Slice(slice) = change else {
        return false;
    };
    if &*slice.key != sc_auth::SLICE_KEY {
        return false;
    }
    let next_user = read_user_urn(app);
    if next_user == *last_user {
        return false;
    }
    *last_user = next_user.clone();
    let handle = app.state::<RecapHandle>();
    handle.clear();
    *next_sync = if next_user.is_some() {
        handle.refresh_window(app).await
    } else {
        None
    };
    true
}

fn read_user_urn(app: &App) -> Option<String> {
    let slice = app.store().get(sc_auth::SLICE_KEY)?;
    slice
        .value
        .get("user")?
        .get("urn")?
        .as_str()
        .map(str::to_owned)
}
