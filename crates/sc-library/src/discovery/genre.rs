use serde::Serialize;
use ts_rs::TS;

use crate::library::Library;

const ENERGY_GENRES: usize = 4;
const HOT: [&str; 14] = [
    "phonk",
    "trap",
    "festival",
    "house",
    "techno",
    "dnb",
    "drum",
    "hardstyle",
    "hyperpop",
    "rave",
    "edm",
    "dubstep",
    "bass",
    "hardcore",
];
const COLD: [&str; 16] = [
    "ambient",
    "lofi",
    "lo-fi",
    "chill",
    "sad",
    "piano",
    "acoustic",
    "soul",
    "jazz",
    "classical",
    "sleep",
    "study",
    "downtempo",
    "r&b",
    "rnb",
    "slow",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct GenreChip {
    pub key: &'static str,
    pub label: &'static str,
    pub color: &'static str,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct GenreShare {
    pub genre: String,
    pub share: f64,
    pub color: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct GenreAura {
    pub genres: Vec<GenreShare>,
    pub energy: f64,
}

pub const GENRES: [GenreChip; 12] = [
    chip("lofi", "Lo-fi", "#8b9dc3"),
    chip("house", "House", "#ff7a59"),
    chip("phonk", "Phonk", "#c026d3"),
    chip("ambient", "Ambient", "#5eead4"),
    chip("rnb", "R&B", "#f0abfc"),
    chip("trap", "Trap", "#fb7185"),
    chip("jazz", "Jazz", "#fbbf24"),
    chip("techno", "Techno", "#60a5fa"),
    chip("indie", "Indie", "#a3e635"),
    chip("soul", "Soul", "#fca5a5"),
    chip("dnb", "DnB", "#34d399"),
    chip("hyperpop", "Hyperpop", "#e879f9"),
];

const fn chip(key: &'static str, label: &'static str, color: &'static str) -> GenreChip {
    GenreChip { key, label, color }
}

impl Library {
    pub fn genre_aura(&self, urns: &[String], count: usize, fallback: Option<&str>) -> GenreAura {
        let genres: Vec<Option<String>> = urns
            .iter()
            .filter_map(|urn| self.0.entities.track(urn))
            .map(|track| track.genre)
            .collect();
        let shares = top_genres(&genres, count, fallback);
        let names: Vec<String> = shares.iter().map(|share| share.genre.clone()).collect();
        GenreAura {
            energy: vibe_energy(&names),
            genres: shares,
        }
    }
}

pub fn genre_color(name: &str) -> Option<String> {
    if let Some(fixed) = GENRES.iter().find(|chip| chip.key == name.to_lowercase()) {
        return Some(fixed.color.to_string());
    }
    if name.is_empty() {
        return None;
    }
    let hash = name.encode_utf16().fold(0i32, |hash, unit| {
        hash.wrapping_mul(31).wrapping_add(i32::from(unit))
    });
    let hue = (i64::from(hash).abs() % 360) as f64;
    Some(hex(hsl(hue, 0.7, 0.62)))
}

pub fn genre_energy(name: &str) -> f64 {
    let name = name.to_lowercase();
    if HOT.iter().any(|hot| name.contains(hot)) {
        0.85
    } else if COLD.iter().any(|cold| name.contains(cold)) {
        0.2
    } else {
        0.5
    }
}

pub fn vibe_energy(genres: &[String]) -> f64 {
    let top: Vec<&String> = genres.iter().take(ENERGY_GENRES).collect();
    if top.is_empty() {
        return 0.5;
    }
    top.iter().map(|genre| genre_energy(genre)).sum::<f64>() / top.len() as f64
}

pub fn top_genres(
    genres: &[Option<String>],
    count: usize,
    fallback: Option<&str>,
) -> Vec<GenreShare> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    let mut tagged = 0;
    for genre in genres.iter().flatten().map(|genre| genre.trim()) {
        if genre.is_empty() {
            continue;
        }
        tagged += 1;
        match counts.iter_mut().find(|(known, _)| known == genre) {
            Some((_, seen)) => *seen += 1,
            None => counts.push((genre.to_string(), 1)),
        }
    }
    if let (true, Some(fallback)) = (counts.is_empty(), fallback.map(str::trim))
        && !fallback.is_empty()
    {
        counts.push((fallback.to_string(), 1));
        tagged = 1;
    }
    counts.sort_by_key(|(_, seen)| std::cmp::Reverse(*seen));
    counts
        .into_iter()
        .take(count)
        .map(|(genre, seen)| GenreShare {
            share: if tagged > 0 {
                seen as f64 / tagged as f64
            } else {
                0.0
            },
            color: genre_color(&genre).unwrap_or_default(),
            genre,
        })
        .collect()
}

fn hsl(hue: f64, saturation: f64, lightness: f64) -> [u8; 3] {
    let h = hue.rem_euclid(360.0) / 360.0;
    let q = if lightness < 0.5 {
        lightness * (1.0 + saturation)
    } else {
        lightness + saturation - lightness * saturation
    };
    let p = 2.0 * lightness - q;
    let channel = |t: f64| {
        let t = t.rem_euclid(1.0);
        let value = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (value * 255.0).round() as u8
    };
    [channel(h + 1.0 / 3.0), channel(h), channel(h - 1.0 / 3.0)]
}

fn hex([red, green, blue]: [u8; 3]) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curated_genres_keep_their_color_and_others_hash_to_a_hex() {
        assert_eq!(genre_color("Phonk").as_deref(), Some("#c026d3"));
        assert_eq!(genre_color(""), None);
        let hashed = genre_color("shoegaze").unwrap();
        assert_eq!(hashed.len(), 7);
        assert_eq!(genre_color("shoegaze").unwrap(), hashed);
        assert_eq!(hex(hsl(0.0, 0.7, 0.62)), "#e25a5a");
    }

    #[test]
    fn energy_follows_hot_and_cold_words() {
        assert_eq!(genre_energy("Dark Phonk"), 0.85);
        assert_eq!(genre_energy("lo-fi beats"), 0.2);
        assert_eq!(genre_energy("pop"), 0.5);
        assert_eq!(vibe_energy(&[]), 0.5);
        assert_eq!(vibe_energy(&["trap".into(), "jazz".into()]), 0.525);
    }

    #[test]
    fn top_genres_rank_by_count_and_fall_back() {
        let genres = vec![
            Some("rock".into()),
            Some(" rock ".into()),
            Some("jazz".into()),
            None,
        ];
        let top = top_genres(&genres, 2, None);
        assert_eq!(top[0].genre, "rock");
        assert!((top[0].share - 2.0 / 3.0).abs() < 1e-9);
        assert_eq!(top[1].genre, "jazz");
        let fallback = top_genres(&[None], 3, Some("ambient"));
        assert_eq!(
            (fallback[0].genre.as_str(), fallback[0].share),
            ("ambient", 1.0)
        );
    }
}
