use crate::cover::to_hex;
use crate::types::{Rgb, ScenePalette};

pub const SCENE_SAMPLE_SIZE: u32 = 48;

#[derive(Clone, Copy)]
struct Cluster {
    color: [f64; 3],
    weight: f64,
}

pub fn scene_palette_from_pixels(rgba: &[u8]) -> Option<ScenePalette> {
    let (bins, total) = bin_pixels(rgba);
    if total == 0.0 {
        return None;
    }
    let clusters = cluster_bins(bins);
    let dominant_idx = 0usize;
    let dominant = clusters[dominant_idx];
    let common: Vec<usize> = (0..clusters.len())
        .filter(|&i| clusters[i].weight / total >= 0.075)
        .collect();
    let score = |cluster: Cluster| {
        (cluster.weight / total) * 1.6
            + chroma_of(cluster.color) / 255.0
            + (luma(cluster.color) / 180.0).min(1.0) * 0.18
    };
    let mut colourful: Vec<usize> = (0..clusters.len())
        .filter(|&i| clusters[i].weight / total >= 0.018 && has_color(clusters[i].color))
        .collect();
    colourful.sort_by(|&a, &b| score(clusters[b]).total_cmp(&score(clusters[a])));
    let chromatic = colourful.first().copied().or_else(|| {
        common
            .iter()
            .copied()
            .find(|&i| has_color(clusters[i].color))
    });
    let dark = max_channel(dominant.color) < 40.0 && luma(dominant.color) < 28.0;
    let contrast = if dark {
        common.iter().copied().find(|&i| {
            let color = clusters[i].color;
            max_channel(color) >= 50.0 && luma(color) > luma(dominant.color) + 20.0
        })
    } else {
        None
    };
    let first_idx = chromatic.or(contrast).unwrap_or(dominant_idx);
    let first = clusters[first_idx];
    let apart =
        |&i: &usize| i != first_idx && distance(clusters[i].color, first.color) > 48.0 * 48.0;
    let second_idx = if contrast.is_some() {
        dominant_idx
    } else {
        colourful
            .iter()
            .copied()
            .find(apart)
            .or_else(|| common.iter().copied().find(apart))
            .unwrap_or(first_idx)
    };
    let light_idx = common.iter().copied().fold(dominant_idx, |best, i| {
        if luma(clusters[i].color) > luma(clusters[best].color) {
            i
        } else {
            best
        }
    });
    let neutral_dark =
        dark && chromatic.is_none() && contrast.is_none() && chroma_of(dominant.color) <= 8.0;
    let neutral_light =
        chromatic.is_none() && luma(first.color) > 208.0 && chroma_of(first.color) <= 28.0;
    let neutral = neutral_dark || neutral_light;
    let ink = [
        round_u8(dominant.color[0] * 0.085),
        round_u8(dominant.color[1] * 0.085),
        round_u8(dominant.color[2] * 0.085),
    ];
    let primary = if neutral {
        [38, 38, 42]
    } else {
        round_rgb(first.color)
    };
    let secondary = if neutral {
        [10, 10, 12]
    } else {
        round_rgb(clusters[second_idx].color)
    };
    let highlight = if neutral {
        [104, 104, 112]
    } else {
        round_rgb(clusters[light_idx].color)
    };
    let key = format!("cover:{}:{}", to_hex(primary), to_hex(secondary));
    Some(ScenePalette {
        colors: [ink, primary, secondary, highlight],
        key,
    })
}

fn bin_pixels(pixels: &[u8]) -> (Vec<Cluster>, f64) {
    let mut index = [None::<usize>; 4096];
    let mut bins = Vec::new();
    let mut total = 0.0;
    for &[pr, pg, pb, pa] in pixels.as_chunks::<4>().0 {
        let weight = f64::from(pa) / 255.0;
        if weight < 0.5 {
            continue;
        }
        let color = [f64::from(pr), f64::from(pg), f64::from(pb)];
        let key = (usize::from(pr >> 4) << 8) | (usize::from(pg >> 4) << 4) | usize::from(pb >> 4);
        if let Some(pos) = index[key] {
            merge_color(&mut bins[pos], Cluster { color, weight });
        } else {
            index[key] = Some(bins.len());
            bins.push(Cluster { color, weight });
        }
        total += weight;
    }
    (bins, total)
}

fn cluster_bins(mut bins: Vec<Cluster>) -> Vec<Cluster> {
    bins.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    let mut clusters: Vec<Cluster> = Vec::new();
    for bin in bins {
        let mut closest: Option<usize> = None;
        let mut closest_distance = 56.0 * 56.0;
        for (idx, candidate) in clusters.iter().enumerate() {
            let d = distance(bin.color, candidate.color);
            if d >= closest_distance {
                continue;
            }
            closest = Some(idx);
            closest_distance = d;
        }
        if let Some(idx) = closest {
            merge_color(&mut clusters[idx], bin);
        } else {
            clusters.push(bin);
        }
    }
    clusters.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    clusters
}

fn merge_color(target: &mut Cluster, added: Cluster) {
    let total = target.weight + added.weight;
    for i in 0..3 {
        target.color[i] = (target.color[i] * target.weight + added.color[i] * added.weight) / total;
    }
    target.weight = total;
}

fn luma([r, g, b]: [f64; 3]) -> f64 {
    r * 0.2126 + g * 0.7152 + b * 0.0722
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dr = a[0] - b[0];
    let dg = a[1] - b[1];
    let db = a[2] - b[2];
    dr * dr + dg * dg + db * db
}

fn max_channel([r, g, b]: [f64; 3]) -> f64 {
    r.max(g).max(b)
}

fn chroma_of([r, g, b]: [f64; 3]) -> f64 {
    r.max(g).max(b) - r.min(g).min(b)
}

fn has_color(color: [f64; 3]) -> bool {
    let high = max_channel(color);
    let chroma = chroma_of(color);
    high >= 24.0 && chroma >= 9.0 && (chroma >= 24.0 || chroma / high >= 0.16)
}

fn round_rgb([r, g, b]: [f64; 3]) -> Rgb {
    [round_u8(r), round_u8(g), round_u8(b)]
}

fn round_u8(value: f64) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}
