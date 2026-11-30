use std::time::{SystemTime, UNIX_EPOCH};

use crate::normalize::normalize;
use crate::types::{EqCustomPreset, Settings};

pub const EQ_FREQUENCIES: [u32; 10] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
pub const EQ_BAND_COUNT: usize = EQ_FREQUENCIES.len();
pub(crate) const DEFAULT_EQ_GAINS: [f64; EQ_BAND_COUNT] = [0.0; EQ_BAND_COUNT];
pub const EQ_MIN_GAIN: f64 = -12.0;
pub const EQ_MAX_GAIN: f64 = 12.0;
pub const EQ_PREAMP_MIN: f64 = -24.0;
pub const EQ_PREAMP_MAX: f64 = 6.0;
pub const EQ_CUSTOM_PRESET_LIMIT: usize = 20;
pub const EQ_PRESET_NAME_MAX: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqBuiltinPreset {
    pub id: &'static str,
    pub gains: [f64; EQ_BAND_COUNT],
}

pub const EQ_PRESETS: [EqBuiltinPreset; 11] = [
    EqBuiltinPreset {
        id: "flat",
        gains: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    },
    EqBuiltinPreset {
        id: "bassBoost",
        gains: [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    },
    EqBuiltinPreset {
        id: "bassDestroyer",
        gains: [12.0, 12.0, 10.0, 7.0, 3.0, 0.0, -2.0, -4.0, -4.0, -5.0],
    },
    EqBuiltinPreset {
        id: "trebleBoost",
        gains: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 4.0, 5.0, 6.0],
    },
    EqBuiltinPreset {
        id: "vocal",
        gains: [-2.0, -1.0, 0.0, 2.0, 4.0, 4.0, 3.0, 1.0, 0.0, -1.0],
    },
    EqBuiltinPreset {
        id: "rock",
        gains: [4.0, 3.0, 1.0, 0.0, -1.0, 0.0, 2.0, 3.0, 4.0, 4.0],
    },
    EqBuiltinPreset {
        id: "electronic",
        gains: [5.0, 4.0, 2.0, 0.0, -1.0, 0.0, 1.0, 3.0, 4.0, 5.0],
    },
    EqBuiltinPreset {
        id: "classical",
        gains: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -2.0, -3.0, -3.0, -4.0],
    },
    EqBuiltinPreset {
        id: "loudness",
        gains: [5.0, 4.0, 1.0, 0.0, -1.0, 0.0, -1.0, 0.0, 3.0, 4.0],
    },
    EqBuiltinPreset {
        id: "vShape",
        gains: [5.0, 3.0, 1.0, -1.0, -3.0, -3.0, -1.0, 1.0, 3.0, 5.0],
    },
    EqBuiltinPreset {
        id: "nightMode",
        gains: [-3.0, -2.0, 0.0, 2.0, 3.0, 3.0, 2.0, 0.0, -2.0, -4.0],
    },
];

pub(crate) fn builtin_preset(id: &str) -> Option<&'static EqBuiltinPreset> {
    EQ_PRESETS.iter().find(|preset| preset.id == id)
}

pub(crate) fn clean_preset_name(raw: &str) -> String {
    raw.trim().chars().take(EQ_PRESET_NAME_MAX).collect()
}

pub(crate) fn is_valid_preset_id(id: &str, custom: &[EqCustomPreset]) -> bool {
    id == "custom" || builtin_preset(id).is_some() || custom.iter().any(|p| p.id == id)
}

pub(crate) fn set_band(settings: &mut Settings, index: usize, gain: f64) -> Result<(), String> {
    if index >= EQ_BAND_COUNT {
        return Err(format!(
            "eq band index {index} out of range 0..{EQ_BAND_COUNT}"
        ));
    }
    if !gain.is_finite() {
        return Err("eq gain must be finite".to_owned());
    }
    settings.eq_gains[index] = gain;
    settings.eq_preset = "custom".to_owned();
    normalize(settings);
    Ok(())
}

pub(crate) fn apply_preset(settings: &mut Settings, id: &str) -> Result<(), String> {
    if let Some(preset) = builtin_preset(id) {
        settings.eq_gains = preset.gains;
        settings.eq_preamp = None;
        settings.eq_preset = preset.id.to_owned();
    } else if let Some(custom) = settings.eq_custom_presets.iter().find(|p| p.id == id) {
        settings.eq_gains = custom.gains;
        settings.eq_preamp = custom.preamp;
        settings.eq_preset = custom.id.clone();
    } else {
        return Err(format!("unknown eq preset {id}"));
    }
    normalize(settings);
    Ok(())
}

pub(crate) fn save_custom_preset(
    settings: &mut Settings,
    raw_name: &str,
) -> Result<EqCustomPreset, String> {
    let name = clean_preset_name(raw_name);
    if name.is_empty() {
        return Err("custom preset name must not be empty".to_owned());
    }
    let lowered = name.to_lowercase();
    let gains = settings.eq_gains;
    let preamp = settings.eq_preamp;
    let id = if let Some(existing) = settings
        .eq_custom_presets
        .iter_mut()
        .find(|p| p.name.to_lowercase() == lowered)
    {
        existing.name = name;
        existing.gains = gains;
        existing.preamp = preamp;
        existing.id.clone()
    } else {
        if settings.eq_custom_presets.len() >= EQ_CUSTOM_PRESET_LIMIT {
            return Err(format!(
                "custom preset limit of {EQ_CUSTOM_PRESET_LIMIT} reached"
            ));
        }
        let id = next_preset_id(&settings.eq_custom_presets);
        settings.eq_custom_presets.push(EqCustomPreset {
            id: id.clone(),
            name,
            gains,
            preamp,
        });
        id
    };
    settings.eq_preset = id.clone();
    normalize(settings);
    Ok(settings
        .eq_custom_presets
        .iter()
        .find(|p| p.id == id)
        .cloned()
        .expect("saved preset exists"))
}

pub(crate) fn delete_custom_preset(settings: &mut Settings, id: &str) {
    settings.eq_custom_presets.retain(|p| p.id != id);
    normalize(settings);
}

fn next_preset_id(existing: &[EqCustomPreset]) -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let base = format!("user-{}", to_base36(ms));
    if !existing.iter().any(|p| p.id == base) {
        return base;
    }
    let mut seq = 1u32;
    loop {
        let candidate = format!("{base}-{seq}");
        if !existing.iter().any(|p| p.id == candidate) {
            return candidate;
        }
        seq += 1;
    }
}

fn to_base36(mut value: u128) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if value == 0 {
        return "0".to_owned();
    }
    let mut buf = Vec::new();
    while value > 0 {
        buf.push(DIGITS[(value % 36) as usize]);
        value /= 36;
    }
    buf.reverse();
    String::from_utf8(buf).expect("base36 digits are ascii")
}
