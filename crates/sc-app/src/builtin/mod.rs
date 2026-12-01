mod info;
mod opener;
mod window;

pub use info::AppInfo;
pub use opener::OpenUrl;
pub(crate) use window::window_slice;
pub use window::{SetFullscreen, WINDOW_KEY, WindowState};

use crate::builder::Builder;

pub(crate) fn register(app: &mut Builder) {
    app.method("app.info", info::info)
        .method("window.minimize", window::minimize)
        .method("window.toggle_maximize", window::toggle_maximize)
        .method("window.close", window::close)
        .method("window.start_drag", window::start_drag)
        .method("window.set_fullscreen", window::set_fullscreen)
        .method("window.is_fullscreen", window::is_fullscreen)
        .method("opener.open_url", opener::open_url);
}
