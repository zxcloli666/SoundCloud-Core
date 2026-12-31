mod ab;
mod args;
mod autopilot;
mod clock;
mod controls;
mod deck;
mod edit;
mod event;
mod inputs;
mod knobs;
mod legacy;
mod output;
mod player;
mod prefs;
mod preview;
mod queue;
mod reads;
mod recommend;
mod room;
mod rpc;
mod sleep;
mod sound;
mod spectrum;
mod state;
mod stored;
mod taste;
mod telemetry;
mod types;
mod view;

#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod queue_tests;
#[cfg(test)]
mod sleep_tests;
#[cfg(test)]
mod sound_tests;
#[cfg(test)]
mod stored_tests;

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

use sc_api::Api;
use sc_app::Builder;
use sc_store::{Error as StoreError, Store};
use tokio::sync::{broadcast, watch};

use crate::autopilot::Pilot;
use crate::inputs::Inputs;
use crate::player::{EVENTS, Inner};

pub use ab::AB_MIN_GAP;
pub use args::{
    PlayerAbCycle, PlayerAbNudge, PlayerAdd, PlayerContext, PlayerIndex, PlayerMove, PlayerOrigin,
    PlayerPitch, PlayerPitchMode, PlayerPlay, PlayerPlayAt, PlayerRate, PlayerRepeat, PlayerSeek,
    PlayerShuffle, PlayerSleepStart, PlayerTrack, PlayerTracks, PlayerTrimClear, PlayerTrimSet,
    PlayerVolume,
};
pub use deck::{
    DECK_KEY, LocalFiles, NOTICE_EVENT, NoticeKind, Pace, Parts, PlayerDeck, PlayerNotice, bind,
};
pub use event::{
    ENDED_EVENT, EndReason, PlayerEvent, QueueEnded, SKIPPED_EVENT, SkipReason, TrackSkipped,
    TrackStart,
};
pub use inputs::{Director, LikesFeed, StartGate, TrackFilter};
pub use output::{OUTPUT_KEY, PlayerOutput, PlayerOutputSet, PlayerSink};
pub use player::{Player, Timing};
pub use preview::{
    PREVIEW_ENDED_EVENT, PREVIEW_KEY, PlayerPreview, PlayerPreviewEnded, PlayerPreviewKind,
    PlayerPreviewPause, PlayerPreviewPhase, PlayerPreviewPlay, PlayerPreviewStarted,
    PlayerPreviewStop, PlayerPreviewVolume,
};
pub use recommend::{WaveAsk, WaveBatch, WavePreviewAsk, WaveSeed, WaveSnapshot};
pub use room::SavedQueue;
pub use sleep::SLEEP_MOST;
pub use sound::{
    PITCH_MAX, PITCH_MIN, RATE_DEFAULT, RATE_MAX, RATE_MIN, VOLUME_DEFAULT, VOLUME_MAX,
    VOLUME_START, clamp_pitch, clamp_rate, effective_pitch, restarts_on_prev,
};
pub use spectrum::SPECTRUM_STREAM;
pub use stored::{QUEUE_BEHIND, QUEUE_WINDOW};
pub use taste::{TasteKind, TasteNote};
pub use types::{
    AbBound, AbLoop, Action, PitchMode, PlaybackQuality, PlaybackSource, QueueContext,
    QueueContextKind, QueueOrigin, RepeatMode, SleepKind,
};
pub use view::{
    CLOCK_KEY, NOW_KEY, PlayerClock, PlayerNow, PlayerQueue, PlayerSleep, QUEUE_KEY, SLEEP_KEY,
};

pub fn register(
    app: &mut Builder,
    store: &Store,
    api: &Api,
    timing: Timing,
) -> Result<Player, StoreError> {
    let doc = stored::open(store, &app.config().data_dir)?;
    let telemetry = telemetry::TelemetryQueue::open(store, api.clone())?;
    let state = doc.get().into_state();
    let initial_clock = view::PlayerClock::of(&state);
    let drawing = app.watch_drawing();
    let inner = Inner {
        now: app.slice(NOW_KEY, view::PlayerNow::of(&state)),
        queue: app.slice(QUEUE_KEY, view::PlayerQueue::of(&state)),
        queue_changed: watch::Sender::new(None),
        clock: app.slice(CLOCK_KEY, initial_clock),
        sleep: app.slice(SLEEP_KEY, view::PlayerSleep::default()),
        ended: app.event(ENDED_EVENT),
        skipped: app.event(SKIPPED_EVENT),
        state: Mutex::new(state),
        inputs: Mutex::new(Inputs::default()),
        pilot: Mutex::new(Pilot::default()),
        events: broadcast::Sender::new(EVENTS),
        notes: broadcast::Sender::new(EVENTS),
        taste: watch::Sender::new(0),
        playing: watch::Sender::new(None),
        clock_tx: watch::Sender::new(initial_clock),
        drawing: drawing.clone(),
        clock_task: Mutex::new(None),
        telemetry_task: Mutex::new(None),
        doc,
        telemetry,
        api: api.clone(),
        app_store: app.store().clone(),
        store: store.clone(),
        runtime: app.runtime().clone(),
        timing,
        short_track_min_ms: AtomicU64::new(deck::taste::SHORT_TRACK_MIN_MS),
    };
    let player = Player(Arc::new(inner));
    let clock_task = app
        .runtime()
        .spawn(clock::watch_drawing(player.downgrade(), drawing))
        .abort_handle();
    *player::lock(&player.0.clock_task) = Some(clock_task);
    let telemetry_task = app
        .runtime()
        .spawn(telemetry::run(player.downgrade()))
        .abort_handle();
    *player::lock(&player.0.telemetry_task) = Some(telemetry_task);
    player.change(|state| state.queue.touch());
    app.provide(player.clone());
    rpc::register_methods(app);
    Ok(player)
}
