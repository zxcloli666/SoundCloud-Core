mod cache;
mod downsample;
mod fetch;
mod rpc;
mod types;
mod url;
mod waveform;

use sc_app::Builder;
use sc_net::Net;

pub use cache::{CACHE_LIMIT, CACHE_TTL};
pub use downsample::{
    BAR_FLOOR, BAR_SCALE, BAR_SPAN, DEFAULT_HEIGHT, EMPTY_LEVEL, downsample, window_slice,
};
pub use fetch::{MAX_BODY_BYTES, MAX_SAMPLES};
pub use types::{MAX_BARS, METHOD_BARS, RawWaveform, WaveformBars, WaveformBarsArgs};
pub use url::normalize_url;
pub use waveform::Waveform;

pub fn register(app: &mut Builder, net: Net) -> Waveform {
    let waveform = Waveform::new(net, app.runtime().clone());
    app.provide(waveform.clone());
    rpc::register_methods(app);
    waveform
}
