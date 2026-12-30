use crate::types::{CoverPalette, Rgb};

pub const COVER_SAMPLE_SIZE: u32 = 32;
const HUE_BINS: usize = 12;

const COVER_MIN_CHROMA: f64 = 0.10;
const COVER_MIN_SAT: f64 = 0.18;
const COVER_MIN_PIXEL_WEIGHT: f64 = 0.035;
const COVER_MIN_TOP_WEIGHT_RATIO: f64 = 0.04;
const COVER_MIN_TOP_COUNT_RATIO: f64 = 0.05;

#[derive(Clone, Copy, Default)]
struct Bin {
    weight: f64,
    count: usize,
    r: f64,
    g: f64,
    b: f64,
}

pub fn rgb_to_hsl([r, g, b]: Rgb) -> (f64, f64, f64) {
    let rn = f64::from(r) / 255.0;
    let gn = f64::from(g) / 255.0;
    let bn = f64::from(b) / 255.0;
    let max = rn.max(gn).max(bn);
    let min = rn.min(gn).min(bn);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == rn {
        ((gn - bn) / d) % 6.0
    } else if max == gn {
        (bn - rn) / d + 2.0
    } else {
        (rn - gn) / d + 4.0
    };
    ((h * 60.0 + 360.0) % 360.0, s, l)
}

pub fn hsl_to_rgb(h: f64, s: f64, l: f64) -> Rgb {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (((h / 60.0) % 2.0) - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    [
        round_u8((r + m) * 255.0),
        round_u8((g + m) * 255.0),
        round_u8((b + m) * 255.0),
    ]
}

pub fn to_hex([r, g, b]: Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

pub fn accent_from_rgb(rgb: Rgb) -> Option<String> {
    let (h, s, _) = rgb_to_hsl(rgb);
    if s < 0.12 {
        return None;
    }
    Some(to_hex(hsl_to_rgb(h, s.clamp(0.55, 0.9), 0.6)))
}

pub fn tint_from_rgb(rgb: Rgb) -> Rgb {
    let (h, s, l) = rgb_to_hsl(rgb);
    if s < 0.08 {
        return rgb;
    }
    hsl_to_rgb(h, s.clamp(0.45, 0.85), l.clamp(0.42, 0.6))
}

pub fn shift_hue(rgb: Rgb, degrees: f64) -> Rgb {
    let (h, s, l) = rgb_to_hsl(rgb);
    let shifted = (((h + degrees) % 360.0) + 360.0) % 360.0;
    hsl_to_rgb(shifted, s, l)
}

pub fn palette_from_pixels(rgba: &[u8]) -> CoverPalette {
    let count = rgba.len() / 4;
    if count == 0 {
        return CoverPalette {
            average: [0, 0, 0],
            primary: [0, 0, 0],
            secondary: [0, 0, 0],
            tint_primary: [0, 0, 0],
            tint_secondary: [0, 0, 0],
            accent: None,
        };
    }
    let mut bins = [Bin::default(); HUE_BINS];
    let mut r = 0.0;
    let mut g = 0.0;
    let mut b = 0.0;
    for &[pr, pg, pb, _] in rgba.as_chunks::<4>().0 {
        let px = [pr, pg, pb];
        r += f64::from(px[0]);
        g += f64::from(px[1]);
        b += f64::from(px[2]);
        let max = px[0].max(px[1]).max(px[2]);
        let min = px[0].min(px[1]).min(px[2]);
        let chroma = f64::from(max - min) / 255.0;
        let (h, s, l) = rgb_to_hsl(px);
        let weight = s * s * (1.0 - (2.0 * l - 1.0).abs());
        if chroma < COVER_MIN_CHROMA || s < COVER_MIN_SAT || weight < COVER_MIN_PIXEL_WEIGHT {
            continue;
        }
        let idx = ((h / (360.0 / HUE_BINS as f64)).floor() as usize) % HUE_BINS;
        bins[idx].weight += weight;
        bins[idx].count += 1;
        bins[idx].r += f64::from(px[0]) * weight;
        bins[idx].g += f64::from(px[1]) * weight;
        bins[idx].b += f64::from(px[2]) * weight;
    }
    let n = count as f64;
    let average = [round_u8(r / n), round_u8(g / n), round_u8(b / n)];
    let mut ranked: Vec<(usize, Bin)> = bins
        .into_iter()
        .enumerate()
        .filter(|(_, bin)| bin.weight > 0.0)
        .collect();
    ranked.sort_by(|a, c| c.1.weight.total_cmp(&a.1.weight));
    let Some(&(top_idx, top)) = ranked.first() else {
        let tint = tint_from_rgb(average);
        return CoverPalette {
            average,
            primary: average,
            secondary: average,
            tint_primary: tint,
            tint_secondary: tint,
            accent: None,
        };
    };
    if top.weight < n * COVER_MIN_TOP_WEIGHT_RATIO
        || (top.count as f64) < n * COVER_MIN_TOP_COUNT_RATIO
    {
        let tint = tint_from_rgb(average);
        return CoverPalette {
            average,
            primary: average,
            secondary: average,
            tint_primary: tint,
            tint_secondary: tint,
            accent: None,
        };
    }
    let primary = bin_color(top);
    let distance = |idx: usize| {
        let d = idx.abs_diff(top_idx);
        d.min(HUE_BINS - d)
    };
    let second = ranked
        .iter()
        .find(|&&(idx, bin)| distance(idx) >= 2 && bin.weight >= top.weight * 0.12);
    let secondary = second
        .map(|&(_, bin)| bin_color(bin))
        .unwrap_or_else(|| shift_hue(primary, 40.0));
    CoverPalette {
        average,
        primary,
        secondary,
        tint_primary: tint_from_rgb(primary),
        tint_secondary: tint_from_rgb(secondary),
        accent: accent_from_rgb(primary),
    }
}

fn bin_color(bin: Bin) -> Rgb {
    [
        round_u8(bin.r / bin.weight),
        round_u8(bin.g / bin.weight),
        round_u8(bin.b / bin.weight),
    ]
}

fn round_u8(value: f64) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}
