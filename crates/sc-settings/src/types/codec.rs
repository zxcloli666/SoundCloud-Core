use serde::{Deserialize, Deserializer, de};

use crate::limits::{normalize_audio_cache_limit, normalize_image_cache_limit};

use super::CROSSFADE_MAX_SEC;

pub(super) fn de_crossfade<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u8, D::Error> {
    let value = f64::deserialize(deserializer)?;
    if !value.is_finite() {
        return Err(de::Error::custom("crossfadeSec must be finite"));
    }
    Ok((value + 0.5).floor().clamp(0.0, CROSSFADE_MAX_SEC as f64) as u8)
}

pub(super) fn de_audio_cache_limit<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<i32, D::Error> {
    let value = f64::deserialize(deserializer)?;
    if !value.is_finite() {
        return Err(de::Error::custom("audioCacheLimitMB must be finite"));
    }
    Ok(normalize_audio_cache_limit(value))
}

pub(super) fn de_image_cache_limit<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<i32, D::Error> {
    let value = f64::deserialize(deserializer)?;
    if !value.is_finite() {
        return Err(de::Error::custom("cache limit must be finite"));
    }
    Ok(normalize_image_cache_limit(value))
}

pub(super) fn de_finite_f64<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    let value = f64::deserialize(deserializer)?;
    if !value.is_finite() {
        return Err(de::Error::custom("value must be finite"));
    }
    Ok(value)
}

pub(super) fn de_opt_finite_f64<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<f64>, D::Error> {
    let value = Option::<f64>::deserialize(deserializer)?;
    if let Some(n) = value
        && !n.is_finite()
    {
        return Err(de::Error::custom("value must be finite"));
    }
    Ok(value)
}

pub(super) fn de_eq_gains<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<[f64; 10], D::Error> {
    let gains = <[f64; 10]>::deserialize(deserializer)?;
    if gains.iter().any(|g| !g.is_finite()) {
        return Err(de::Error::custom("eq gain must be finite"));
    }
    Ok(gains)
}
