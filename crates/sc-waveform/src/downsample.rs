pub const DEFAULT_HEIGHT: f32 = 140.0;
pub const EMPTY_LEVEL: f64 = 0.35;
pub const BAR_FLOOR: f64 = 0.18;
pub const BAR_SPAN: f64 = 0.82;
pub const BAR_SCALE: f64 = 0.95;

pub fn downsample(samples: &[f32], height: f32, count: usize) -> Vec<f64> {
    if count == 0 {
        return Vec::new();
    }
    if samples.is_empty() {
        return vec![EMPTY_LEVEL; count];
    }
    let scale_height = if height.is_finite() && height > 0.0 {
        f64::from(height)
    } else {
        f64::from(DEFAULT_HEIGHT)
    };
    let len = samples.len();
    let bucket = len as f64 / count as f64;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let start = ((i as f64) * bucket).floor() as usize;
        let start = start.min(len - 1);
        let end = ((((i + 1) as f64) * bucket).floor() as usize)
            .max(start + 1)
            .min(len);
        let mut sum = 0.0f64;
        let mut n = 0usize;
        for &sample in &samples[start..end] {
            if sample.is_finite() {
                sum += f64::from(sample.max(0.0));
                n += 1;
            }
        }
        let avg = if n > 0 {
            sum / (n as f64) / scale_height
        } else {
            EMPTY_LEVEL
        };
        out.push(BAR_FLOOR + (avg * BAR_SCALE).clamp(0.0, BAR_SPAN));
    }
    out
}

pub fn window_slice(samples: &[f32], start_ms: u32, length_ms: u32, duration_ms: u32) -> &[f32] {
    if samples.is_empty() || duration_ms == 0 || length_ms == 0 {
        return &[];
    }
    let len = samples.len();
    let n = len as f64;
    let dur = f64::from(duration_ms);
    let from = ((n * f64::from(start_ms)) / dur).floor() as usize;
    let to = ((n * f64::from(start_ms.saturating_add(length_ms))) / dur).ceil() as usize;
    let from = from.min(len - 1);
    let to = to.max(from + 1).min(len);
    &samples[from..to]
}
