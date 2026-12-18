use image::RgbaImage;

const EXPONENT: f32 = 5.0;
const OPAQUE_CORNER: u8 = 250;

pub fn apply_squircle_if_opaque(image: &mut RgbaImage) {
    let (width, height) = image.dimensions();
    if width < 8 || height < 8 || !has_opaque_corners(image) {
        return;
    }
    let half_w = width as f32 * 0.5;
    let half_h = height as f32 * 0.5;
    let inv_w = 1.0 / half_w;
    let inv_h = 1.0 / half_h;

    for y in 0..height {
        let ny = ((y as f32 + 0.5) - half_h).abs() * inv_h;
        for x in 0..width {
            let nx = ((x as f32 + 0.5) - half_w).abs() * inv_w;
            let coverage = squircle_coverage(nx, ny, inv_w, inv_h);
            if coverage <= 0.0 {
                image.get_pixel_mut(x, y).0[3] = 0;
            } else if coverage < 1.0 {
                let pixel = image.get_pixel_mut(x, y);
                pixel.0[3] = (f32::from(pixel.0[3]) * coverage).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

fn has_opaque_corners(image: &RgbaImage) -> bool {
    let (w, h) = image.dimensions();
    let corners = [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)];
    corners
        .into_iter()
        .all(|(x, y)| image.get_pixel(x, y).0[3] >= OPAQUE_CORNER)
}

fn squircle_coverage(nx: f32, ny: f32, inv_w: f32, inv_h: f32) -> f32 {
    let f = nx.powf(EXPONENT) + ny.powf(EXPONENT) - 1.0;
    let gx = EXPONENT * nx.powf(EXPONENT - 1.0) * inv_w;
    let gy = EXPONENT * ny.powf(EXPONENT - 1.0) * inv_h;
    let grad = (gx * gx + gy * gy).sqrt();
    if grad <= 1e-6 {
        return if f <= 0.0 { 1.0 } else { 0.0 };
    }
    let signed_px = f / grad;
    (0.5 - signed_px).clamp(0.0, 1.0)
}
