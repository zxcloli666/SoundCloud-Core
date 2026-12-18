use std::io::Cursor;

use image::{ImageFormat, Rgba, RgbaImage};

use crate::catalog;
use crate::error::AppIconError;
use crate::picture::*;

fn encode_format(picture: &RgbaImage, format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, format).unwrap();
    out.into_inner()
}

#[test]
fn every_preset_decodes_as_a_512_square() {
    for id in catalog::preset_ids() {
        let image = decode(catalog::preset_art(id).unwrap()).unwrap();
        assert_eq!(image.dimensions(), (512, 512), "{id}");
    }
}

#[test]
fn refuses_empty_broken_unsupported_and_oversized_inputs() {
    assert_eq!(decode(&[]), Err(AppIconError::Empty));
    assert_eq!(
        decode(b"not a picture"),
        Err(AppIconError::UnsupportedFormat)
    );

    let too_many_bytes = vec![0u8; MAX_BYTES + 1];
    assert_eq!(decode(&too_many_bytes), Err(AppIconError::TooLarge));

    let truncated_png = [137u8, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13];
    assert!(matches!(
        decode(&truncated_png),
        Err(AppIconError::InvalidImage(_))
    ));

    let bmp = [b'B', b'M', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!(decode(&bmp), Err(AppIconError::UnsupportedFormat));

    let oversized_png = encode(&RgbaImage::new(MAX_SIDE + 1, 1)).unwrap();
    assert_eq!(decode(&oversized_png), Err(AppIconError::TooLarge));
}

#[test]
fn accepts_png_jpeg_and_webp() {
    let sample = RgbaImage::from_pixel(16, 16, Rgba([40, 120, 200, 255]));
    let png = encode_format(&sample, ImageFormat::Png);
    let webp = encode_format(&sample, ImageFormat::WebP);
    let rgb = image::DynamicImage::ImageRgba8(sample).to_rgb8();
    let mut jpeg = Cursor::new(Vec::new());
    rgb.write_to(&mut jpeg, ImageFormat::Jpeg).unwrap();

    for raw in [png, webp, jpeg.into_inner()] {
        let (prepared, out_png) = prepare(&raw).unwrap();
        assert_eq!(prepared.dimensions(), (16, 16));
        assert_eq!(decode(&out_png).unwrap().dimensions(), (16, 16));
    }
}

#[test]
fn crops_non_square_from_center_and_caps_stored_size() {
    let mut wide = RgbaImage::from_pixel(20, 10, Rgba([255, 0, 0, 255]));
    for y in 0..10 {
        for x in 5..15 {
            wide.put_pixel(x, y, Rgba([0, 255, 0, 255]));
        }
    }
    let (prepared, _) = prepare(&encode(&wide).unwrap()).unwrap();
    assert_eq!(prepared.dimensions(), (10, 10));
    assert_eq!(prepared.get_pixel(5, 5).0, [0, 255, 0, 255]);
    assert!(prepared.get_pixel(0, 0).0[3] < 255);
    assert!(prepared.get_pixel(9, 9).0[3] < 255);

    let oversized = RgbaImage::from_pixel(600, 600, Rgba([12, 34, 56, 255]));
    let (capped, _) = prepare(&encode(&oversized).unwrap()).unwrap();
    assert_eq!(capped.dimensions(), (STORED_SIZE, STORED_SIZE));
    assert_eq!(capped.get_pixel(256, 256).0, [12, 34, 56, 255]);
    assert_eq!(capped.get_pixel(0, 0).0[3], 0);
    assert_eq!(capped.get_pixel(256, 0).0[3], 255);

    let small = fit(&capped, 64);
    assert_eq!(small.dimensions(), (64, 64));
}

#[test]
fn keeps_existing_transparency_untouched_when_corners_are_transparent() {
    let mut shaped = RgbaImage::from_pixel(64, 64, Rgba([0, 0, 0, 0]));
    for y in 4..60 {
        for x in 4..60 {
            shaped.put_pixel(x, y, Rgba([20, 180, 90, 255]));
        }
    }
    let (prepared, _) = prepare(&encode(&shaped).unwrap()).unwrap();
    assert_eq!(prepared.get_pixel(4, 4).0, [20, 180, 90, 255]);
    assert_eq!(prepared.get_pixel(0, 0).0[3], 0);
}
