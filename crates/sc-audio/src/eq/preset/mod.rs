use biquad::{Coefficients, Q_BUTTERWORTH_F64, Type};

use super::curve::{self, CURVE_RATE, design, magnitude_db, response_db, round_tenth};
use crate::types::{EQ_BANDS, EQ_FREQS, EQ_PREAMP_MAX_DB, EQ_PREAMP_MIN_DB, EQ_Q};

const GRAPHIC_STEP: f64 = 1.0563;
const SKIPPED_CHARS: usize = 60;

#[derive(serde::Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum EqFormat {
    Apo,
    Graphic,
}

#[derive(serde::Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct EqImport {
    pub gains: [f64; EQ_BANDS],
    pub preamp: Option<f64>,
    pub used: usize,
    pub skipped: Vec<String>,
    pub deviation: f64,
}

enum Line {
    Filter(Coefficients<f64>),
    Off,
    Unsupported,
}

#[derive(Default)]
struct Preset {
    filters: Vec<Coefficients<f64>>,
    graphics: Vec<Vec<(f64, f64)>>,
    preamp: Option<f64>,
    skipped: Vec<String>,
}

pub fn decode(bytes: &[u8]) -> String {
    match bytes {
        [0xFF, 0xFE, rest @ ..] => {
            let units: Vec<u16> = rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .collect();
            String::from_utf16_lossy(&units)
        }
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

pub fn import(text: &str) -> Result<EqImport, String> {
    let is_peace = text
        .lines()
        .any(|line| line.trim().eq_ignore_ascii_case("[frequencies]"));
    let mut preset = if is_peace {
        read_peace(text)
    } else {
        read_apo(text)
    };

    preset.graphics.retain(|points| !points.is_empty());
    if preset.filters.is_empty() && preset.graphics.is_empty() {
        return Err("no_filters".into());
    }

    let target: Vec<f64> = curve::grid()
        .into_iter()
        .map(|frequency| {
            let parametric: f64 = preset
                .filters
                .iter()
                .map(|filter| magnitude_db(filter, frequency))
                .sum();
            let graphic: f64 = preset
                .graphics
                .iter()
                .map(|points| interpolate(points, frequency))
                .sum();
            parametric + graphic
        })
        .collect();
    let level = if preset.graphics.is_empty() {
        0.0
    } else {
        round_tenth(median(&target))
    };
    let shape: Vec<f64> = target.iter().map(|value| value - level).collect();
    let fit = curve::fit(&shape);
    let preamp = match preset.preamp {
        Some(gain) => Some(gain + level),
        None => (level < 0.0).then_some(level),
    }
    .map(|gain| round_tenth(gain.clamp(EQ_PREAMP_MIN_DB, EQ_PREAMP_MAX_DB)));

    Ok(EqImport {
        gains: fit.gains,
        preamp,
        used: preset.filters.len() + preset.graphics.len(),
        skipped: preset.skipped,
        deviation: fit.deviation,
    })
}

fn read_apo(text: &str) -> Preset {
    let mut preset = Preset::default();
    let mut first_channel = true;

    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let is_eq = key == "preamp" || key == "graphiceq" || key.starts_with("filter");
        if key == "channel" {
            first_channel = value
                .split_whitespace()
                .any(|channel| matches!(channel.to_ascii_lowercase().as_str(), "all" | "l" | "1"));
            continue;
        }
        if !is_eq {
            continue;
        }
        let skip = || line.chars().take(SKIPPED_CHARS).collect::<String>();
        if !first_channel {
            if key != "preamp" {
                preset.skipped.push(skip());
            }
            continue;
        }
        if key == "preamp" {
            match value.split_whitespace().next().and_then(number) {
                Some(gain) => preset.preamp = Some(preset.preamp.unwrap_or(0.0) + gain),
                None => preset.skipped.push(skip()),
            }
        } else if key == "graphiceq" {
            preset.graphics.push(graphic_points(value));
        } else {
            match filter(value) {
                Line::Filter(coefficients) => preset.filters.push(coefficients),
                Line::Off => {}
                Line::Unsupported => preset.skipped.push(skip()),
            }
        }
    }
    preset
}

fn read_peace(text: &str) -> Preset {
    let mut entries: Vec<(String, String, &str, &str)> = Vec::new();
    let mut section = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            section = name.trim().to_ascii_lowercase();
        } else if let Some((key, value)) = line.split_once('=') {
            entries.push((
                section.clone(),
                key.trim().to_ascii_lowercase(),
                value.trim(),
                line,
            ));
        }
    }
    let get = |section: &str, key: &str| {
        entries
            .iter()
            .find(|(entry_section, entry_key, _, _)| entry_section == section && entry_key == key)
            .map(|&(_, _, value, line)| (value, line))
    };

    let mut preset = Preset::default();
    if let Some((value, line)) = get("general", "preamp") {
        match number(value) {
            Some(gain) => preset.preamp = Some(gain),
            None => preset.skipped.push(line.to_string()),
        }
    }
    let graphic = get("general", "graphiceq").is_some_and(|(value, _)| value == "1");
    let mut points = Vec::new();
    for band in 1.. {
        let Some(frequency) = get("frequencies", &format!("frequency{band}"))
            .and_then(|(value, _)| number(value))
            .filter(|&frequency| frequency > 0.0)
        else {
            break;
        };
        let gain = match get("gains", &format!("gain{band}")) {
            None => 0.0,
            Some((value, line)) => match number(value) {
                Some(gain) => gain,
                None => {
                    preset.skipped.push(line.to_string());
                    continue;
                }
            },
        };
        if graphic {
            points.push((frequency, gain));
            continue;
        }
        let kind = get("filters", &format!("filter{band}"));
        let shape = match kind.map_or("0", |(value, _)| value) {
            "0" => Type::PeakingEQ(gain),
            "4" => Type::LowShelf(gain),
            "5" => Type::HighShelf(gain),
            _ => {
                preset
                    .skipped
                    .extend(kind.map(|(_, line)| line.to_string()));
                continue;
            }
        };
        if gain == 0.0 {
            continue;
        }
        let q = get("qualities", &format!("quality{band}"))
            .and_then(|(value, _)| number(value))
            .filter(|&q| q > 0.0)
            .unwrap_or(default_q(&shape));
        if let Some(coefficients) = design(shape, frequency, q, CURVE_RATE) {
            preset.filters.push(coefficients);
        }
    }
    if graphic {
        preset.graphics.push(points);
    }

    for (section, key, value, line) in &entries {
        let per_speaker = (section == "general" && key.starts_with("preamp") && key != "preamp")
            || (section.starts_with("gains") && section != "gains")
            || (section.starts_with("filters") && section != "filters");
        if per_speaker && number(value) != Some(0.0) {
            preset.skipped.push(line.to_string());
        }
    }
    preset
}

pub fn export(gains: &[f64; EQ_BANDS], preamp: f64, format: EqFormat) -> String {
    match format {
        EqFormat::Apo => {
            let mut text = format!("Preamp: {preamp:.1} dB\n");
            for band in 0..EQ_BANDS {
                let (kind, q) = if band == 0 {
                    ("LSC", Q_BUTTERWORTH_F64)
                } else if band == EQ_BANDS - 1 {
                    ("HSC", Q_BUTTERWORTH_F64)
                } else {
                    ("PK", EQ_Q)
                };
                text.push_str(&format!(
                    "Filter {}: ON {kind} Fc {} Hz Gain {:.1} dB Q {q:.2}\n",
                    band + 1,
                    EQ_FREQS[band],
                    gains[band],
                ));
            }
            text
        }
        EqFormat::Graphic => {
            let points: Vec<String> = graphic_frequencies()
                .into_iter()
                .map(|frequency| {
                    let gain = round_tenth(response_db(gains, frequency) + preamp);
                    format!("{frequency} {gain:.1}")
                })
                .collect();
            format!("GraphicEQ: {}\n", points.join("; "))
        }
    }
}

fn graphic_frequencies() -> Vec<f64> {
    let mut frequencies: Vec<f64> = (0..)
        .map(|step| (20.0 * GRAPHIC_STEP.powi(step)).round())
        .take_while(|&frequency| frequency <= 20_000.0)
        .collect();
    frequencies.dedup();
    frequencies
}

fn number(token: &str) -> Option<f64> {
    let token = token.replace(',', ".").to_ascii_lowercase();
    let (digits, scale) = if let Some(digits) = token.strip_suffix("khz") {
        (digits, 1000.0)
    } else {
        let digits = token
            .strip_suffix("hz")
            .or_else(|| token.strip_suffix("db"))
            .unwrap_or(&token);
        (digits, 1.0)
    };
    digits
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .map(|value| value * scale)
}

fn filter(value: &str) -> Line {
    let tokens: Vec<&str> = value.split_whitespace().collect();
    if tokens.first().map(|state| state.eq_ignore_ascii_case("on")) != Some(true) {
        return Line::Off;
    }
    let Some(kind) = tokens.get(1).map(|kind| kind.to_ascii_uppercase()) else {
        return Line::Off;
    };

    let mut frequency = None;
    let mut gain = None;
    let mut q = None;
    let mut index = 2;
    while index < tokens.len() {
        let key = tokens[index].to_ascii_lowercase();
        let next = tokens.get(index + 1).copied().and_then(number);
        match key.as_str() {
            "fc" => {
                let scale = match tokens.get(index + 2) {
                    Some(unit) if unit.eq_ignore_ascii_case("khz") => 1000.0,
                    _ => 1.0,
                };
                frequency = next.map(|value| value * scale);
            }
            "gain" => gain = next,
            "q" => q = next,
            "bw" => {
                let octaves = tokens.get(index + 2).copied().and_then(number);
                q = octaves.map(|octaves| {
                    let width = 2f64.powf(octaves);
                    width.sqrt() / (width - 1.0)
                });
            }
            _ => {}
        }
        index += 1;
    }

    let Some(frequency) = frequency.filter(|&frequency| frequency > 0.0) else {
        return Line::Unsupported;
    };
    let Some(gain) = gain else {
        return Line::Unsupported;
    };
    let shape = match kind.as_str() {
        "PK" | "PEQ" => Type::PeakingEQ(gain),
        "LS" | "LSC" | "LSQ" => Type::LowShelf(gain),
        "HS" | "HSC" | "HSQ" => Type::HighShelf(gain),
        _ => return Line::Unsupported,
    };
    let q = q.filter(|&q| q > 0.0).unwrap_or(default_q(&shape));
    match design(shape, frequency, q, CURVE_RATE) {
        Some(coefficients) => Line::Filter(coefficients),
        None => Line::Unsupported,
    }
}

fn default_q(shape: &Type<f64>) -> f64 {
    if matches!(shape, Type::PeakingEQ(_)) {
        EQ_Q
    } else {
        Q_BUTTERWORTH_F64
    }
}

fn graphic_points(value: &str) -> Vec<(f64, f64)> {
    let mut points: Vec<(f64, f64)> = value
        .split(';')
        .filter_map(|pair| {
            let mut parts = pair.split_whitespace();
            let frequency = parts.next().and_then(number)?;
            let gain = parts.next().and_then(number)?;
            (frequency > 0.0).then_some((frequency, gain))
        })
        .collect();
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points
}

fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted[sorted.len() / 2]
}

fn interpolate(points: &[(f64, f64)], frequency: f64) -> f64 {
    let after = points.partition_point(|&(at, _)| at < frequency);
    if after == 0 {
        return points[0].1;
    }
    if after == points.len() {
        return points[points.len() - 1].1;
    }
    let (low_frequency, low_gain) = points[after - 1];
    let (high_frequency, high_gain) = points[after];
    let position = (frequency / low_frequency).ln() / (high_frequency / low_frequency).ln();
    low_gain + (high_gain - low_gain) * position
}

#[cfg(test)]
mod tests;
