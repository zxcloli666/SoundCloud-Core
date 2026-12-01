use crate::scene::scene_palette_from_pixels;
use crate::types::Rgb;

fn mix_rgba(parts: &[([u8; 4], usize)]) -> Vec<u8> {
    let mut out = Vec::new();
    for &(px, count) in parts {
        for _ in 0..count {
            out.extend_from_slice(&px);
        }
    }
    out
}

fn mix(parts: &[(Rgb, usize)]) -> Vec<u8> {
    let mut out = Vec::new();
    for &(rgb, count) in parts {
        for _ in 0..count {
            out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
    }
    out
}

#[test]
fn empty_or_transparent_pixels_return_none() {
    assert_eq!(scene_palette_from_pixels(&[]), None);
    let transparent = mix_rgba(&[([200, 40, 40, 0], 100), ([40, 200, 40, 127], 100)]);
    assert_eq!(scene_palette_from_pixels(&transparent), None);
}

#[test]
fn scene_palette_table_cases() {
    let red = [220, 40, 40];
    let blue = [40, 90, 220];
    let near_red = [235, 55, 50];
    let dark = [16, 16, 18];
    let bright_gray = [180, 180, 180];
    let near_white = [235, 235, 235];

    let one = scene_palette_from_pixels(&mix(&[(red, 100)])).unwrap();
    assert_eq!(one.colors, [[19, 3, 3], red, red, red]);
    assert_eq!(one.key, "cover:#dc2828:#dc2828");

    let two_far = scene_palette_from_pixels(&mix(&[(red, 70), (blue, 30)])).unwrap();
    assert_eq!(two_far.colors[0], [19, 3, 3]);
    assert_eq!(two_far.colors[1], red);
    assert_eq!(two_far.colors[2], blue);
    assert_eq!(two_far.colors[3], blue);
    assert_eq!(two_far.key, "cover:#dc2828:#285adc");

    let merged = scene_palette_from_pixels(&mix(&[(red, 50), (near_red, 50)])).unwrap();
    assert_eq!(merged.colors[1], [228, 48, 45]);
    assert_eq!(merged.colors[2], [228, 48, 45]);

    let dark_neutral = scene_palette_from_pixels(&mix(&[(dark, 100)])).unwrap();
    assert_eq!(
        dark_neutral.colors,
        [[1, 1, 2], [38, 38, 42], [10, 10, 12], [104, 104, 112]]
    );
    assert_eq!(dark_neutral.key, "cover:#26262a:#0a0a0c");

    let light_neutral = scene_palette_from_pixels(&mix(&[(near_white, 100)])).unwrap();
    assert_eq!(
        light_neutral.colors,
        [[20, 20, 20], [38, 38, 42], [10, 10, 12], [104, 104, 112]]
    );
    assert_eq!(light_neutral.key, "cover:#26262a:#0a0a0c");

    let dark_with_contrast =
        scene_palette_from_pixels(&mix(&[(dark, 80), (bright_gray, 20)])).unwrap();
    assert_eq!(dark_with_contrast.colors[1], bright_gray);
    assert_eq!(dark_with_contrast.colors[2], dark);
    assert_eq!(dark_with_contrast.colors[3], bright_gray);
}

#[test]
fn equal_weight_bins_break_ties_deterministically_by_first_seen() {
    let a = [220, 40, 40];
    let b = [40, 220, 40];
    let pixels = mix(&[(a, 50), (b, 50)]);
    let first = scene_palette_from_pixels(&pixels).unwrap();
    for _ in 0..8 {
        assert_eq!(scene_palette_from_pixels(&pixels).unwrap(), first);
    }
}
