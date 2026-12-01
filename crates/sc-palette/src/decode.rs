use std::io::Cursor;

use image::imageops::FilterType;
use image::{DynamicImage, ImageReader, Limits};

use crate::cover::{COVER_SAMPLE_SIZE, palette_from_pixels};
use crate::scene::{SCENE_SAMPLE_SIZE, scene_palette_from_pixels};
use crate::types::{CoverPalette, ScenePalette};

pub const MAX_COVER_BYTES: usize = 16 * 1024 * 1024;
const MAX_DIMENSION: u32 = 8192;
const MAX_ALLOC: u64 = 64 * 1024 * 1024;

pub fn decode_cover_palette(bytes: &[u8]) -> Option<CoverPalette> {
    let img = decode_image(bytes)?;
    let rgba = sample_rgba(&img, COVER_SAMPLE_SIZE);
    Some(palette_from_pixels(&rgba))
}

pub fn decode_scene_palette(bytes: &[u8]) -> Option<ScenePalette> {
    let img = decode_image(bytes)?;
    let rgba = sample_rgba(&img, SCENE_SAMPLE_SIZE);
    scene_palette_from_pixels(&rgba)
}

pub fn decode_both(bytes: &[u8]) -> (Option<CoverPalette>, Option<ScenePalette>) {
    let Some(img) = decode_image(bytes) else {
        return (None, None);
    };
    let cover = palette_from_pixels(&sample_rgba(&img, COVER_SAMPLE_SIZE));
    let scene = scene_palette_from_pixels(&sample_rgba(&img, SCENE_SAMPLE_SIZE));
    (Some(cover), scene)
}

fn decode_image(bytes: &[u8]) -> Option<DynamicImage> {
    if bytes.is_empty() || bytes.len() > MAX_COVER_BYTES {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    if img.width() == 0 || img.height() == 0 {
        return None;
    }
    Some(img)
}

fn sample_rgba(img: &DynamicImage, size: u32) -> Vec<u8> {
    if img.width() == size && img.height() == size {
        img.to_rgba8().into_raw()
    } else {
        img.resize_exact(size, size, FilterType::Triangle)
            .to_rgba8()
            .into_raw()
    }
}
