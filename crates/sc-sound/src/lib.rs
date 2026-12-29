mod catalog;
mod controller;
mod curve;
mod eq;
mod fx;
mod presets;
mod speed;
mod tokens;
mod track;
mod transfer;

#[cfg(test)]
mod controller_tests;
#[cfg(test)]
mod curve_tests;
#[cfg(test)]
mod fx_tests;
#[cfg(test)]
mod tokens_tests;
#[cfg(test)]
mod track_tests;

pub use catalog::{CATALOG_KEY, EffectScene, EqBand, EqBounds, FxRanges, SoundCatalog, catalog};
pub use controller::{SoundController, SoundError, SoundOutput, SoundState};
pub use curve::{
    CURVE_HEIGHT, CURVE_WIDTH, GAIN_STEP, Point, band_at, band_x, clamp_gain, curve_path,
    curve_points, gain_at, gain_y,
};
pub use eq::{CUSTOM, Equalizer, FLAT};
pub use fx::{
    BASS_DB_RANGE, DEFAULT_WARMTH, EFFECT_PRESETS, EIGHT_D_HZ_RANGE, EffectPreset, Fx, FxPatch,
    REVERB_PRESETS, REVERB_RANGE, ROOM_RANGE, Range, ReverbPreset, ReverbSpace, WARMTH_RANGE,
};
pub use presets::{
    EQ_BAND_COUNT, EQ_CUSTOM_PRESET_LIMIT, EQ_FREQUENCIES, EQ_MAX_GAIN, EQ_MIN_GAIN, EQ_PREAMP_MAX,
    EQ_PREAMP_MIN, EQ_PRESET_NAME_MAX, EQ_PRESETS, EqBuiltinPreset, EqCustomPreset, builtin_preset,
    clean_preset_name, is_valid_preset_id, keep_custom_preset,
};
pub use sc_dsp::{EqParams, FxSettings};
pub use speed::{
    PITCH_MAX, PITCH_MIN, PitchMode, RATE_DEFAULT, RATE_MAX, RATE_MIN, Speed, clamp_pitch,
    clamp_rate,
};
pub use tokens::{
    SoundSnapshot, SoundToken, format_gain, format_pitch, format_rate, shapes_sound, sound_tokens,
    speaks_for_itself,
};
pub use track::{Active, TRACK_SOUND_CAP, TrackSound, Tracks};
pub use transfer::{
    EQ_FILE_MAX, EQ_OPEN_EXTENSIONS, EQ_SAVE_EXTENSIONS, EqFileFormat, EqImported, NO_FILTERS,
    auto_preamp, decode_eq_bytes, export_eq_text, import_eq_text,
};
