use crate::cover::{
    accent_from_rgb, hsl_to_rgb, palette_from_pixels, rgb_to_hsl, shift_hue, tint_from_rgb, to_hex,
};
use crate::types::{Rgb, art, cover_src};

fn solid(rgb: Rgb, count: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(count * 4);
    for _ in 0..count {
        out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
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
fn hsl_round_trips_match_ts_math() {
    let samples: [Rgb; 12] = [
        [0, 0, 0],
        [255, 255, 255],
        [128, 128, 128],
        [255, 0, 0],
        [0, 255, 0],
        [0, 0, 255],
        [255, 255, 0],
        [0, 255, 255],
        [255, 0, 255],
        [255, 85, 0],
        [42, 137, 210],
        [185, 64, 142],
    ];
    for rgb in samples {
        let (h, s, l) = rgb_to_hsl(rgb);
        assert!((0.0..360.0).contains(&h), "{rgb:?} -> h={h}");
        assert!((0.0..=1.0).contains(&s), "{rgb:?} -> s={s}");
        assert!((0.0..=1.0).contains(&l), "{rgb:?} -> l={l}");
        let back = hsl_to_rgb(h, s, l);
        assert_eq!(back, rgb, "round trip failed for {rgb:?}");
    }
}

#[test]
fn helper_colors_match_thresholds() {
    let accent_cases: &[(Rgb, Option<&str>)] = &[
        ([120, 120, 120], None),
        ([130, 122, 122], None),
        ([255, 0, 0], Some("#f53d3d")),
        ([0, 128, 255], Some("#3d99f5")),
    ];
    for &(rgb, expected) in accent_cases {
        assert_eq!(
            accent_from_rgb(rgb).as_deref(),
            expected,
            "accent_from_rgb({rgb:?})"
        );
    }

    assert_eq!(tint_from_rgb([100, 100, 100]), [100, 100, 100]);
    assert_eq!(tint_from_rgb([255, 0, 0]), hsl_to_rgb(0.0, 0.85, 0.5));
    assert_eq!(tint_from_rgb([40, 10, 10]), hsl_to_rgb(0.0, 0.6, 0.42));
    assert_eq!(to_hex([255, 85, 0]), "#ff5500");
    assert_eq!(to_hex([0, 9, 15]), "#00090f");
    assert_eq!(shift_hue([255, 0, 0], 40.0), hsl_to_rgb(40.0, 1.0, 0.5));
    assert_eq!(shift_hue([255, 0, 0], 360.0), [255, 0, 0]);
}

#[test]
fn art_and_cover_src_rewrite_first_large_segment() {
    let art_cases = [
        (None, "t500x500", None),
        (Some(""), "t500x500", None),
        (Some("   "), "t200x200", None),
        (
            Some("https://i1.sndcdn.com/artworks-1-large.jpg"),
            "t500x500",
            Some("https://i1.sndcdn.com/artworks-1-t500x500.jpg"),
        ),
        (
            Some("https://i1.sndcdn.com/a-large-b-large.jpg"),
            "t200x200",
            Some("https://i1.sndcdn.com/a-t200x200-b-large.jpg"),
        ),
        (
            Some("https://i1.sndcdn.com/artworks-1-t500x500.jpg"),
            "t200x200",
            Some("https://i1.sndcdn.com/artworks-1-t500x500.jpg"),
        ),
    ];
    for (input, size, expected) in art_cases {
        assert_eq!(art(input, size).as_deref(), expected);
    }
    assert_eq!(
        cover_src(Some("https://i1.sndcdn.com/artworks-1-large.jpg")).as_deref(),
        Some("https://i1.sndcdn.com/artworks-1-t200x200.jpg")
    );
}

#[test]
fn palette_from_pixels_table_cases() {
    let red = [230, 30, 30];
    let blue = [30, 80, 230];
    let amber = [230, 150, 30];
    let gray = [120, 120, 120];

    struct Case {
        name: &'static str,
        pixels: Vec<u8>,
        primary: Rgb,
        secondary: Rgb,
        has_accent: bool,
    }

    let cases = [
        Case {
            name: "empty buffer",
            pixels: Vec::new(),
            primary: [0, 0, 0],
            secondary: [0, 0, 0],
            has_accent: false,
        },
        Case {
            name: "gray image gives no accent",
            pixels: solid(gray, 100),
            primary: gray,
            secondary: gray,
            has_accent: false,
        },
        Case {
            name: "one strong hue shifts secondary by 40 deg",
            pixels: solid(red, 100),
            primary: red,
            secondary: shift_hue(red, 40.0),
            has_accent: true,
        },
        Case {
            name: "two hues far apart picks second bin",
            pixels: mix(&[(red, 70), (blue, 30)]),
            primary: red,
            secondary: blue,
            has_accent: true,
        },
        Case {
            name: "two hues close together falls back to shiftHue 40",
            pixels: mix(&[(red, 70), (amber, 30)]),
            primary: red,
            secondary: shift_hue(red, 40.0),
            has_accent: true,
        },
        Case {
            name: "second hue below 0.12 weight ratio falls back to shiftHue 40",
            pixels: mix(&[(red, 92), (blue, 8)]),
            primary: red,
            secondary: shift_hue(red, 40.0),
            has_accent: true,
        },
        Case {
            name: "tiny colored noise on gray falls back to neutral average",
            pixels: mix(&[(gray, 97), (red, 3)]),
            primary: [123, 117, 117],
            secondary: [123, 117, 117],
            has_accent: false,
        },
        Case {
            name: "cream monochrome cover produces no spurious accent",
            pixels: solid([245, 240, 228], 100),
            primary: [245, 240, 228],
            secondary: [245, 240, 228],
            has_accent: false,
        },
        Case {
            name: "slightly tinted dark monochrome cover produces no spurious accent",
            pixels: solid([32, 36, 30], 100),
            primary: [32, 36, 30],
            secondary: [32, 36, 30],
            has_accent: false,
        },
        Case {
            name: "top bin above threshold keeps saturated hue",
            pixels: mix(&[(gray, 92), (red, 8)]),
            primary: red,
            secondary: shift_hue(red, 40.0),
            has_accent: true,
        },
    ];

    for case in cases {
        let palette = palette_from_pixels(&case.pixels);
        assert_eq!(palette.primary, case.primary, "{}: primary", case.name);
        assert_eq!(
            palette.secondary, case.secondary,
            "{}: secondary",
            case.name
        );
        assert_eq!(
            palette.accent.is_some(),
            case.has_accent,
            "{}: accent",
            case.name
        );
        assert_eq!(
            palette.tint_primary,
            tint_from_rgb(palette.primary),
            "{}: tint_primary",
            case.name
        );
        assert_eq!(
            palette.tint_secondary,
            tint_from_rgb(palette.secondary),
            "{}: tint_secondary",
            case.name
        );
    }
}
