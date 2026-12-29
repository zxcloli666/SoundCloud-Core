mod args;
mod effects;
mod eq_file;
mod equalizer;
mod legacy;
mod per_track;
mod rpc;
mod sound;
mod speed;
mod stored;
mod transfer;
mod view;
mod watch;

use std::sync::{Arc, Mutex};

use sc_app::Builder;
use sc_audio::Engine;
use sc_auth::Auth;
use sc_player::Player;
use sc_settings::SettingsHandle;
use sc_store::{Error as StoreError, Store};

use crate::sound::{Inner, Pushed, Slices, State};
use crate::speed::Live;

pub use args::{
    SoundBand, SoundEffect, SoundEqFormat, SoundEqPick, SoundEqSave, SoundEqText, SoundPointer,
    SoundPreamp, SoundPresetId, SoundPresetName, SoundSwitch,
};
pub use sc_sound::{
    CATALOG_KEY, CURVE_HEIGHT, CURVE_WIDTH, DEFAULT_WARMTH, EFFECT_PRESETS, EQ_FILE_MAX,
    EQ_OPEN_EXTENSIONS, EQ_SAVE_EXTENSIONS, EffectPreset, EffectScene, EqBand, EqBounds,
    EqFileFormat, EqImported, Equalizer, Fx, FxPatch, FxRanges, GAIN_STEP, NO_FILTERS, Point,
    REVERB_PRESETS, Range, ReverbPreset, ReverbSpace, SoundCatalog, SoundSnapshot, SoundToken,
    Speed, TRACK_SOUND_CAP, WARMTH_RANGE, band_at, band_x, catalog, clamp_gain, curve_path,
    curve_points, format_gain, format_pitch, format_rate, gain_at, gain_y, shapes_sound,
    sound_tokens, speaks_for_itself,
};
pub use sound::{LOCKED, Sound};
pub use view::{
    EFFECTS_KEY, EQ_KEY, EqPresetItem, PRESETS_KEY, SoundEffects, SoundEq, SoundPresets,
    SoundTokens, SoundTrack, TOKENS_KEY, TRACK_KEY,
};

pub struct Parts {
    pub player: Player,
    pub settings: SettingsHandle,
    pub engine: Engine,
    pub auth: Auth,
}

pub fn register(app: &mut Builder, store: &Store, parts: Parts) -> Result<Sound, StoreError> {
    let (effects, tracks) = stored::open(store, &app.config().data_dir, &parts.settings)?;
    let state = State {
        fx: effects.get(),
        tracks: tracks.get(),
        settings: parts.settings.get(),
        live: Live::default(),
        premium: parts.auth.premium(),
        sleep: false,
        pushed: Pushed::default(),
    };
    let slices = Slices {
        eq: app.slice(EQ_KEY, SoundEq::of(&state.eq())),
        effects: app.slice(EFFECTS_KEY, SoundEffects::of(&state.fx(), state.premium)),
        presets: app.slice(PRESETS_KEY, SoundPresets::of(&state.settings)),
        track: app.slice(TRACK_KEY, SoundTrack::default()),
        tokens: app.slice(TOKENS_KEY, SoundTokens::of(&state.snapshot())),
    };
    app.slice(CATALOG_KEY, catalog());
    let bus = app.store().bus().subscribe();
    let auth = parts.auth.subscribe();
    let sound = Sound(Arc::new(Inner {
        state: Mutex::new(state),
        engine: parts.engine,
        player: parts.player,
        settings: parts.settings,
        auth: parts.auth,
        effects,
        tracks,
        slices,
        picker: app.ports().picker.clone(),
    }));
    sound.start();
    app.provide(sound.clone());
    rpc::register_methods(app);
    app.runtime()
        .spawn(watch::watch(Arc::downgrade(&sound.0), bus, auth));
    Ok(sound)
}
