use std::io::Cursor;

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

use crate::decode::{decode_both, decode_cover_palette, decode_scene_palette};
use crate::types::Rgb;

fn split_image(width: u32, height: u32, left: Rgb, right: Rgb) -> DynamicImage {
    let mut img = RgbaImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let rgb = if x * 10 < width * 7 { left } else { right };
            img.put_pixel(x, y, Rgba([rgb[0], rgb[1], rgb[2], 255]));
        }
    }
    DynamicImage::ImageRgba8(img)
}

fn encode(img: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut buf = Vec::new();
    let img = if format == ImageFormat::Jpeg {
        DynamicImage::ImageRgb8(img.to_rgb8())
    } else {
        img.clone()
    };
    img.write_to(&mut Cursor::new(&mut buf), format).unwrap();
    buf
}

fn close(actual: Rgb, expected: Rgb, tol: u8) -> bool {
    actual[0].abs_diff(expected[0]) <= tol
        && actual[1].abs_diff(expected[1]) <= tol
        && actual[2].abs_diff(expected[2]) <= tol
}

#[test]
fn decodes_and_downscales_jpeg_png_and_webp_fixtures() {
    let red = [230, 30, 30];
    let blue = [30, 80, 230];
    let fixture = split_image(96, 96, red, blue);

    for (name, format, tol) in [
        ("png", ImageFormat::Png, 8),
        ("jpeg", ImageFormat::Jpeg, 20),
        ("webp", ImageFormat::WebP, 8),
    ] {
        let bytes = encode(&fixture, format);
        let cover = decode_cover_palette(&bytes).unwrap_or_else(|| panic!("{name} cover failed"));
        assert!(
            close(cover.primary, red, tol),
            "{name} cover primary {:?}",
            cover.primary
        );
        assert!(
            close(cover.secondary, blue, tol),
            "{name} cover secondary {:?}",
            cover.secondary
        );
        assert!(cover.accent.is_some(), "{name} accent missing");

        let scene = decode_scene_palette(&bytes).unwrap_or_else(|| panic!("{name} scene failed"));
        assert!(
            close(scene.colors[1], red, tol),
            "{name} scene primary {:?}",
            scene.colors[1]
        );
        assert!(
            close(scene.colors[2], blue, tol),
            "{name} scene secondary {:?}",
            scene.colors[2]
        );

        let (both_cover, both_scene) = decode_both(&bytes);
        assert_eq!(both_cover, Some(cover), "{name} decode_both cover");
        assert_eq!(both_scene, Some(scene), "{name} decode_both scene");
    }
}

#[test]
fn invalid_or_empty_bytes_return_none() {
    for bad in [&[][..], b"not an image", &[0xFF, 0xD8, 0xFF, 0x00]] {
        assert_eq!(decode_cover_palette(bad), None);
        assert_eq!(decode_scene_palette(bad), None);
        assert_eq!(decode_both(bad), (None, None));
    }
}
