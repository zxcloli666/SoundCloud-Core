pub const AUDIO_CACHE_OFF: i32 = -1;
pub const CACHE_UNLIMITED: i32 = 0;
pub(crate) const DEFAULT_CACHE_LIMIT_MB: i32 = 1024;

const MB_PER_GB: i32 = 1024;
const MAX_LIMIT_GB: usize = 8;

pub const AUDIO_CACHE_STEPS: [i32; 10] = [
    AUDIO_CACHE_OFF,
    1024,
    2048,
    3072,
    4096,
    5120,
    6144,
    7168,
    8192,
    CACHE_UNLIMITED,
];

pub const IMAGE_CACHE_STEPS: [i32; 6] = [256, 512, 1024, 2048, 4096, CACHE_UNLIMITED];

pub(crate) fn normalize_audio_cache_limit(limit_mb: f64) -> i32 {
    if !limit_mb.is_finite() {
        return DEFAULT_CACHE_LIMIT_MB;
    }
    if limit_mb < 0.0 {
        return AUDIO_CACHE_OFF;
    }
    if limit_mb == CACHE_UNLIMITED as f64 {
        return CACHE_UNLIMITED;
    }
    let gb = (limit_mb / MB_PER_GB as f64).ceil();
    let step = if !gb.is_finite() || gb <= 1.0 {
        1
    } else {
        (gb as usize).min(MAX_LIMIT_GB)
    };
    AUDIO_CACHE_STEPS[step]
}

pub(crate) fn normalize_image_cache_limit(limit_mb: f64) -> i32 {
    if !limit_mb.is_finite() {
        return DEFAULT_CACHE_LIMIT_MB;
    }
    if limit_mb <= CACHE_UNLIMITED as f64 {
        return CACHE_UNLIMITED;
    }
    let step = IMAGE_CACHE_STEPS
        .iter()
        .position(|&mb| mb > CACHE_UNLIMITED && (mb as f64) >= limit_mb)
        .unwrap_or(IMAGE_CACHE_STEPS.len() - 2);
    IMAGE_CACHE_STEPS[step]
}
