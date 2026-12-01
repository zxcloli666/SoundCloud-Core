use sc_app::{App, Builder};
use sc_rpc::RpcError;

use crate::palette::Palette;
use crate::types::{CoverPalette, PaletteUrl, ScenePalette};

pub(crate) fn register_methods(app: &mut Builder) {
    app.method("palette.cover", |app: App, args: PaletteUrl| async move {
        Result::<Option<CoverPalette>, RpcError>::Ok(app.state::<Palette>().cover(&args.url).await)
    })
    .method("palette.scene", |app: App, args: PaletteUrl| async move {
        Result::<Option<ScenePalette>, RpcError>::Ok(app.state::<Palette>().scene(&args.url).await)
    });
}
