use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct AuraPalette {
    pub id: String,
    pub primary: String,
    pub secondary: String,
    pub glow: String,
    pub ring_stops: Vec<String>,
    pub accent_rgb: [u8; 3],
    pub orbs: [String; 3],
    pub light: bool,
}

struct Preset {
    id: &'static str,
    orbs: [&'static str; 3],
    accent: [u8; 3],
}

const PRESETS: [Preset; 7] = [
    Preset {
        id: "aurora",
        orbs: ["#7c3aed", "#06b6d4", "#ec4899"],
        accent: [168, 85, 247],
    },
    Preset {
        id: "magma",
        orbs: ["#ff5500", "#ff0080", "#ff8a00"],
        accent: [255, 85, 0],
    },
    Preset {
        id: "cyber",
        orbs: ["#06b6d4", "#3b82f6", "#10b981"],
        accent: [6, 182, 212],
    },
    Preset {
        id: "void",
        orbs: ["#3f3f46", "#52525b", "#71717a"],
        accent: [212, 212, 220],
    },
    Preset {
        id: "sunset",
        orbs: ["#f97316", "#fb7185", "#a855f7"],
        accent: [251, 113, 133],
    },
    Preset {
        id: "forest",
        orbs: ["#10b981", "#84cc16", "#065f46"],
        accent: [16, 185, 129],
    },
    Preset {
        id: "ocean",
        orbs: ["#0ea5e9", "#06b6d4", "#1e3a8a"],
        accent: [14, 165, 233],
    },
];

fn is_light([r, g, b]: [u8; 3]) -> bool {
    (0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b)) / 255.0 > 0.78
}

fn build_palette(id: &str, orbs: [String; 3], accent: [u8; 3]) -> AuraPalette {
    let glow = format!("rgba({}, {}, {}, 0.36)", accent[0], accent[1], accent[2]);
    let ring_stops = vec![
        orbs[0].clone(),
        orbs[1].clone(),
        orbs[2].clone(),
        orbs[0].clone(),
    ];
    AuraPalette {
        id: id.to_owned(),
        primary: orbs[0].clone(),
        secondary: orbs[1].clone(),
        glow,
        ring_stops,
        accent_rgb: accent,
        orbs,
        light: is_light(accent),
    }
}

fn from_preset(preset: &Preset) -> AuraPalette {
    build_palette(
        preset.id,
        [
            preset.orbs[0].to_owned(),
            preset.orbs[1].to_owned(),
            preset.orbs[2].to_owned(),
        ],
        preset.accent,
    )
}

fn parse_hex(raw: &str) -> Option<[u8; 3]> {
    let trimmed = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    if trimmed.len() != 6 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&trimmed[0..2], 16).ok()?;
    let g = u8::from_str_radix(&trimmed[2..4], 16).ok()?;
    let b = u8::from_str_radix(&trimmed[4..6], 16).ok()?;
    Some([r, g, b])
}

fn rgb_hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn lighten([r, g, b]: [u8; 3], amount: f64) -> [u8; 3] {
    let mix =
        |c: u8| ((f64::from(c) + (255.0 - f64::from(c)) * amount).round() as u16).min(255) as u8;
    [mix(r), mix(g), mix(b)]
}

fn darken([r, g, b]: [u8; 3], amount: f64) -> [u8; 3] {
    let mix = |c: u8| (f64::from(c) * (1.0 - amount)).round().clamp(0.0, 255.0) as u8;
    [mix(r), mix(g), mix(b)]
}

pub fn aura_presets() -> Vec<AuraPalette> {
    PRESETS.iter().map(from_preset).collect()
}

pub fn resolve_aura(aura_id: Option<&str>, custom_hex: Option<&str>) -> AuraPalette {
    let id = aura_id.map(str::trim).unwrap_or("");
    if id.eq_ignore_ascii_case("custom")
        && let Some(rgb) = custom_hex.and_then(parse_hex)
    {
        let c1 = rgb_hex(rgb);
        let c2 = rgb_hex(lighten(rgb, 0.25));
        let c3 = rgb_hex(darken(rgb, 0.35));
        return build_palette("custom", [c1, c2, c3], rgb);
    }
    PRESETS
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(id))
        .map(from_preset)
        .unwrap_or_else(|| from_preset(&PRESETS[0]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_known_presets_and_falls_back_to_aurora() {
        let magma = resolve_aura(Some("magma"), None);
        assert_eq!(magma.id, "magma");
        assert_eq!(magma.primary, "#ff5500");
        assert_eq!(magma.secondary, "#ff0080");
        assert_eq!(magma.glow, "rgba(255, 85, 0, 0.36)");
        assert_eq!(
            magma.ring_stops,
            vec!["#ff5500", "#ff0080", "#ff8a00", "#ff5500"]
        );
        assert!(!magma.light);

        let void = resolve_aura(Some("void"), None);
        assert!(void.light);

        assert_eq!(resolve_aura(None, None).id, "aurora");
        assert_eq!(resolve_aura(Some("unknown"), None).id, "aurora");
        assert_eq!(aura_presets().len(), 7);
    }

    #[test]
    fn custom_hex_validates_and_derives_stops() {
        let custom = resolve_aura(Some("custom"), Some("  #A855F7 "));
        assert_eq!(custom.id, "custom");
        assert_eq!(custom.primary, "#a855f7");
        assert_eq!(custom.accent_rgb, [168, 85, 247]);
        assert_eq!(custom.ring_stops.len(), 4);
        assert_eq!(custom.ring_stops[0], "#a855f7");
        assert_eq!(custom.ring_stops[3], "#a855f7");

        assert_eq!(resolve_aura(Some("custom"), Some("not-hex")).id, "aurora");
        assert_eq!(resolve_aura(Some("custom"), Some("#12345")).id, "aurora");
        assert_eq!(resolve_aura(Some("custom"), None).id, "aurora");
    }
}
