use std::io::Cursor;

use image::imageops::{self, FilterType};
use image::{ImageFormat, ImageReader, Limits, RgbaImage};

use crate::error::AppIconError;

pub const APP_ICON_EXTENSIONS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_SIDE: u32 = 4096;
pub const STORED_SIZE: u32 = 512;

const MAX_ALLOC_BYTES: u64 = 64 * 1024 * 1024;

pub fn decode(bytes: &[u8]) -> Result<RgbaImage, AppIconError> {
    if bytes.is_empty() {
        return Err(AppIconError::Empty);
    }
    if bytes.len() > MAX_BYTES {
        return Err(AppIconError::TooLarge);
    }
    let format = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| AppIconError::InvalidImage(error.to_string()))?
        .format()
        .ok_or(AppIconError::UnsupportedFormat)?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
    ) {
        return Err(AppIconError::UnsupportedFormat);
    }

    let (width, height) = ImageReader::with_format(Cursor::new(bytes), format)
        .into_dimensions()
        .map_err(|error| AppIconError::InvalidImage(error.to_string()))?;
    if width == 0 || height == 0 {
        return Err(AppIconError::InvalidImage(
            "image has zero dimensions".to_owned(),
        ));
    }
    if width > MAX_SIDE || height > MAX_SIDE {
        return Err(AppIconError::TooLarge);
    }

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_ALLOC_BYTES);

    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    reader
        .decode()
        .map(|image| image.into_rgba8())
        .map_err(|error| AppIconError::InvalidImage(error.to_string()))
}

pub fn prepare(bytes: &[u8]) -> Result<(RgbaImage, Vec<u8>), AppIconError> {
    let decoded = decode(bytes)?;
    let squared = square(&decoded);
    let mut normalized = if squared.width() > STORED_SIZE {
        fit(&squared, STORED_SIZE)
    } else {
        squared
    };
    crate::mask::apply_squircle_if_opaque(&mut normalized);
    let png = encode(&normalized)?;
    Ok((normalized, png))
}

pub fn encode(picture: &RgbaImage) -> Result<Vec<u8>, AppIconError> {
    let mut png = Cursor::new(Vec::new());
    picture
        .write_to(&mut png, ImageFormat::Png)
        .map_err(|error| AppIconError::InvalidImage(error.to_string()))?;
    Ok(png.into_inner())
}

pub fn square(picture: &RgbaImage) -> RgbaImage {
    let (width, height) = picture.dimensions();
    if width == height {
        return picture.clone();
    }
    let side = width.min(height);
    let x = (width - side) / 2;
    let y = (height - side) / 2;
    imageops::crop_imm(picture, x, y, side, side).to_image()
}

pub fn fit(picture: &RgbaImage, size: u32) -> RgbaImage {
    let (width, height) = picture.dimensions();
    if width == size && height == size {
        return picture.clone();
    }
    if width == height {
        return imageops::resize(picture, size, size, FilterType::Lanczos3);
    }
    let squared = square(picture);
    if squared.width() == size {
        return squared;
    }
    imageops::resize(&squared, size, size, FilterType::Lanczos3)
}
