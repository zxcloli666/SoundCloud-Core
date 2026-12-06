mod cache;
mod cover;
mod decode;
mod palette;
mod rpc;
mod run;
mod scene;
mod types;

#[cfg(test)]
mod cache_tests;
#[cfg(test)]
mod cover_tests;
#[cfg(test)]
mod decode_tests;
#[cfg(test)]
mod scene_tests;

use std::sync::Arc;

use sc_app::Builder;
use sc_net::Net;
use sc_player::Player;

pub use cache::CACHE_LIMIT;
pub use cover::{
    COVER_SAMPLE_SIZE, accent_from_rgb, hsl_to_rgb, palette_from_pixels, rgb_to_hsl, shift_hue,
    tint_from_rgb, to_hex,
};
pub use decode::{MAX_COVER_BYTES, decode_both, decode_cover_palette, decode_scene_palette};
pub use palette::Palette;
pub use scene::{SCENE_SAMPLE_SIZE, scene_palette_from_pixels};
pub use types::{
    CURRENT_KEY, CoverPalette, CurrentPalette, PaletteUrl, Rgb, SceneColors, ScenePalette, art,
    cover_src,
};

pub struct Deps {
    pub net: Net,
    pub player: Player,
}

pub fn register(app: &mut Builder, deps: Deps) -> Palette {
    let slice = app.slice::<Option<CurrentPalette>>(CURRENT_KEY, None);
    let drawing = app.watch_drawing();
    let palette = Palette::new(
        deps.net,
        deps.player,
        app.runtime().clone(),
        slice,
        drawing.clone(),
    );
    let store = app.store().clone();
    app.provide(palette.clone());
    rpc::register_methods(app);
    app.runtime()
        .spawn(run::run(Arc::downgrade(&palette.0), store, drawing));
    palette
}
