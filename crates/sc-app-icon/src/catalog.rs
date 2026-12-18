pub const DEFAULT: &str = "ember";
pub const CUSTOM: &str = "custom";

const PRESETS: [(&str, &[u8]); 23] = [
    ("ember", include_bytes!("../art/ember.webp")),
    ("mono", include_bytes!("../art/mono.webp")),
    ("glass", include_bytes!("../art/glass.webp")),
    ("dusk", include_bytes!("../art/dusk.webp")),
    ("wave", include_bytes!("../art/wave.webp")),
    ("porcelain", include_bytes!("../art/porcelain.webp")),
    ("sakura", include_bytes!("../art/sakura.webp")),
    ("vinyl", include_bytes!("../art/vinyl.webp")),
    ("aurora", include_bytes!("../art/aurora.webp")),
    ("neon", include_bytes!("../art/neon.webp")),
    ("moon", include_bytes!("../art/moon.webp")),
    ("holo", include_bytes!("../art/holo.webp")),
    ("paper", include_bytes!("../art/paper.webp")),
    ("pixel", include_bytes!("../art/pixel.webp")),
    ("jelly", include_bytes!("../art/jelly.webp")),
    ("gold", include_bytes!("../art/gold.webp")),
    ("phones", include_bytes!("../art/phones.webp")),
    ("cat", include_bytes!("../art/cat.webp")),
    ("synthwave", include_bytes!("../art/synthwave.webp")),
    ("cassette", include_bytes!("../art/cassette.webp")),
    ("classic", include_bytes!("../art/classic.webp")),
    ("frost", include_bytes!("../art/frost.webp")),
    ("polar_night", include_bytes!("../art/polar_night.webp")),
];

pub fn preset_ids() -> impl Iterator<Item = &'static str> {
    PRESETS.iter().map(|(id, _)| *id)
}

pub fn preset_id(raw: &str) -> Option<&'static str> {
    preset_ids().find(|id| *id == raw)
}

pub fn preset_art(id: &str) -> Option<&'static [u8]> {
    PRESETS
        .iter()
        .find(|(known, _)| *known == id)
        .map(|(_, art)| *art)
}
