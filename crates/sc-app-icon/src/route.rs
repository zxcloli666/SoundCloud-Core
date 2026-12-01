use sc_app::{App, Request, Response};

use crate::catalog;
use crate::icon::AppIcon;

const NO_STORE: &str = "no-store";
const FOREVER: &str = "public, max-age=31536000, immutable";

pub(crate) async fn serve(app: App, request: Request) -> Response {
    let name = request.path.trim_start_matches('/');
    if matches!(name, "" | "current" | "current.png") {
        let png = app.state::<AppIcon>().current_png();
        return Response::bytes("image/png", png).header("cache-control", NO_STORE);
    }
    let art = name.strip_suffix(".webp").and_then(catalog::preset_art);
    match art {
        Some(art) => Response::bytes("image/webp", art).header("cache-control", FOREVER),
        None => Response::new(404),
    }
}
