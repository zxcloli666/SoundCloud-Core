pub use sc_sound::{
    EQ_BAND_COUNT, EQ_CUSTOM_PRESET_LIMIT, EQ_FREQUENCIES, EQ_MAX_GAIN, EQ_MIN_GAIN, EQ_PREAMP_MAX,
    EQ_PREAMP_MIN, EQ_PRESET_NAME_MAX, EQ_PRESETS, EqBuiltinPreset, clean_preset_name,
    is_valid_preset_id, keep_custom_preset,
};

pub(crate) const DEFAULT_EQ_GAINS: [f64; EQ_BAND_COUNT] = [0.0; EQ_BAND_COUNT];
