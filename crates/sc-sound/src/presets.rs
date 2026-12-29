use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Deserializer, Serialize, de};

pub const EQ_FREQUENCIES: [u32; 10] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
pub const EQ_BAND_COUNT: usize = EQ_FREQUENCIES.len();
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-types", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct EqCustomPreset {
    pub id: String,
    pub name: String,
    #[serde(deserialize_with = "de_eq_gains")]
    pub gains: [f64; EQ_BAND_COUNT],
    #[serde(default, deserialize_with = "de_opt_finite_f64")]
    pub preamp: Option<f64>,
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

pub fn builtin_preset(id: &str) -> Option<&'static EqBuiltinPreset> {
    EQ_PRESETS.iter().find(|preset| preset.id == id)
}

pub fn clean_preset_name(raw: &str) -> String {
    raw.trim().chars().take(EQ_PRESET_NAME_MAX).collect()
}

pub fn is_valid_preset_id(id: &str, custom: &[EqCustomPreset]) -> bool {
    id == "custom" || builtin_preset(id).is_some() || custom.iter().any(|p| p.id == id)
}

pub fn keep_custom_preset(
    presets: &mut Vec<EqCustomPreset>,
    raw_name: &str,
    gains: [f64; EQ_BAND_COUNT],
    preamp: Option<f64>,
) -> Result<EqCustomPreset, String> {
    let name = clean_preset_name(raw_name);
    if name.is_empty() {
        return Err("custom preset name must not be empty".to_owned());
    }
    let lowered = name.to_lowercase();
    if let Some(existing) = presets
        .iter_mut()
        .find(|p| p.name.to_lowercase() == lowered)
    {
        existing.name = name;
        existing.gains = gains;
        existing.preamp = preamp;
        return Ok(existing.clone());
    }
    if presets.len() >= EQ_CUSTOM_PRESET_LIMIT {
        return Err(format!(
            "custom preset limit of {EQ_CUSTOM_PRESET_LIMIT} reached"
        ));
    }
    let saved = EqCustomPreset {
        id: next_preset_id(presets),
        name,
        gains,
        preamp,
    };
    presets.push(saved.clone());
    Ok(saved)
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

fn de_opt_finite_f64<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<f64>, D::Error> {
    let value = Option::<f64>::deserialize(deserializer)?;
    if let Some(n) = value
        && !n.is_finite()
    {
        return Err(de::Error::custom("value must be finite"));
    }
    Ok(value)
}

fn de_eq_gains<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<[f64; EQ_BAND_COUNT], D::Error> {
    let gains = <[f64; EQ_BAND_COUNT]>::deserialize(deserializer)?;
    if gains.iter().any(|g| !g.is_finite()) {
        return Err(de::Error::custom("eq gain must be finite"));
    }
    Ok(gains)
}
