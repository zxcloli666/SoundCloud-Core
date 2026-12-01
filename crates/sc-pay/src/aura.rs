use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const DEFAULT_CUSTOM_HEX: &str = "#a855f7";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename_all = "lowercase")]
pub enum PayAuraId {
    Aurora,
    Magma,
    Cyber,
    Void,
    Sunset,
    Forest,
    Ocean,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayAura {
    pub id: PayAuraId,
    pub name: String,
    pub orbs: Vec<String>,
    pub accent: Vec<u8>,
    pub name_gradient: String,
}

struct Preset {
    id: PayAuraId,
    name: &'static str,
    orbs: [&'static str; 3],
    accent: [u8; 3],
    stops: &'static [&'static str],
}

const PRESETS: [Preset; 7] = [
    Preset {
        id: PayAuraId::Aurora,
        name: "Aurora",
        orbs: ["#7c3aed", "#06b6d4", "#ec4899"],
        accent: [168, 85, 247],
        stops: &["#c4b5fd", "#f0abfc"],
    },
    Preset {
        id: PayAuraId::Magma,
        name: "Magma",
        orbs: ["#ff5500", "#ff0080", "#ff8a00"],
        accent: [255, 85, 0],
        stops: &["#ffb38a", "#ff5cb1"],
    },
    Preset {
        id: PayAuraId::Cyber,
        name: "Cyber",
        orbs: ["#06b6d4", "#3b82f6", "#10b981"],
        accent: [6, 182, 212],
        stops: &["#67e8f9", "#93c5fd"],
    },
    Preset {
        id: PayAuraId::Void,
        name: "Void",
        orbs: ["#3f3f46", "#52525b", "#71717a"],
        accent: [212, 212, 220],
        stops: &["#d4d4d8"],
    },
    Preset {
        id: PayAuraId::Sunset,
        name: "Sunset",
        orbs: ["#f97316", "#fb7185", "#a855f7"],
        accent: [251, 113, 133],
        stops: &["#fed7aa", "#fda4af"],
    },
    Preset {
        id: PayAuraId::Forest,
        name: "Forest",
        orbs: ["#10b981", "#84cc16", "#065f46"],
        accent: [16, 185, 129],
        stops: &["#bbf7d0", "#86efac"],
    },
    Preset {
        id: PayAuraId::Ocean,
        name: "Ocean",
        orbs: ["#0ea5e9", "#06b6d4", "#1e3a8a"],
        accent: [14, 165, 233],
        stops: &["#bae6fd", "#7dd3fc"],
    },
];

const INK: &str = "rgb(var(--ink))";
const MIX: &str = "var(--ink-lift-mix)";

fn lift(color: &str) -> String {
    format!("color-mix(in srgb, {color}, {INK} {MIX})")
}

fn gradient(stops: &[&str]) -> String {
    match stops {
        [one] => format!(
            "linear-gradient(110deg, {INK} 0%, {INK} 30%, {} 50%, {INK} 70%, {INK} 100%)",
            lift(one)
        ),
        [a, b] => format!(
            "linear-gradient(110deg, {INK} 0%, {INK} 28%, {} 45%, {} 58%, {INK} 75%, {INK} 100%)",
            lift(a),
            lift(b)
        ),
        _ => String::new(),
    }
}

impl Preset {
    fn aura(&self) -> PayAura {
        PayAura {
            id: self.id,
            name: self.name.to_string(),
            orbs: self.orbs.iter().map(|c| c.to_string()).collect(),
            accent: self.accent.to_vec(),
            name_gradient: gradient(self.stops),
        }
    }
}

pub fn default_aura() -> PayAura {
    PRESETS[0].aura()
}

pub fn parse_hex(raw: &str) -> Option<[u8; 3]> {
    let digits = raw.strip_prefix('#').unwrap_or(raw);
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    Some([(value >> 16) as u8, (value >> 8) as u8, value as u8])
}

pub fn normalize_hex(raw: &str) -> Option<String> {
    parse_hex(raw).map(to_hex)
}

fn to_hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn lighten(rgb: [u8; 3], amount: f64) -> [u8; 3] {
    rgb.map(|c| {
        (f64::from(c) + (255.0 - f64::from(c)) * amount)
            .round()
            .min(255.0) as u8
    })
}

fn darken(rgb: [u8; 3], amount: f64) -> [u8; 3] {
    rgb.map(|c| (f64::from(c) * (1.0 - amount)).round() as u8)
}

pub fn aura_from_hex(raw: &str) -> Option<PayAura> {
    let rgb = parse_hex(raw)?;
    let (c1, c2, c3) = (
        to_hex(rgb),
        to_hex(lighten(rgb, 0.25)),
        to_hex(darken(rgb, 0.35)),
    );
    let lighter = to_hex(lighten(rgb, 0.5));
    Some(PayAura {
        id: PayAuraId::Custom,
        name: "Custom".to_string(),
        orbs: vec![c1, c2.clone(), c3],
        accent: rgb.to_vec(),
        name_gradient: gradient(&[&lighter, &c2]),
    })
}

pub fn resolve_aura(aura_id: Option<&str>, custom_hex: Option<&str>) -> PayAura {
    let Some(id) = aura_id.filter(|id| !id.is_empty()) else {
        return default_aura();
    };
    if id == "custom"
        && let Some(aura) = custom_hex.and_then(aura_from_hex)
    {
        return aura;
    }
    PRESETS
        .iter()
        .find(|preset| aura_id_str(preset.id) == id)
        .map_or_else(default_aura, Preset::aura)
}

pub fn aura_id_str(id: PayAuraId) -> &'static str {
    match id {
        PayAuraId::Aurora => "aurora",
        PayAuraId::Magma => "magma",
        PayAuraId::Cyber => "cyber",
        PayAuraId::Void => "void",
        PayAuraId::Sunset => "sunset",
        PayAuraId::Forest => "forest",
        PayAuraId::Ocean => "ocean",
        PayAuraId::Custom => "custom",
    }
}

pub fn presets() -> Vec<PayAura> {
    PRESETS.iter().map(Preset::aura).collect()
}
