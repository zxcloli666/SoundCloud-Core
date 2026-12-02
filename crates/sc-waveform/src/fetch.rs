use std::sync::Arc;

use sc_net::Net;
use sc_net::wreq::header::HeaderMap;
use serde::Deserialize;

use crate::cache::{Entry, Outcome};
use crate::downsample::DEFAULT_HEIGHT;
use crate::types::RawWaveform;

pub const MAX_BODY_BYTES: usize = 1024 * 1024;
pub const MAX_SAMPLES: usize = 65_536;

#[derive(Deserialize)]
struct WireWaveform {
    #[serde(default)]
    height: f32,
    #[serde(default)]
    samples: Vec<f32>,
}

pub(crate) async fn fetch_raw(net: &Net, url: &str) -> Outcome {
    let (status, body) = net.relayed_image(url, &HeaderMap::new()).await;
    if (400..500).contains(&status) {
        tracing::debug!(status, url, "[Waveform] permanent miss");
        return Outcome::Store(Entry::Empty);
    }
    if !(200..300).contains(&status) {
        tracing::debug!(status, url, "[Waveform] transient fetch failure");
        return Outcome::Transient;
    }
    match decode(&body) {
        Some(raw) => Outcome::Store(Entry::Ready(Arc::new(raw))),
        None => {
            tracing::debug!(len = body.len(), url, "[Waveform] empty or invalid payload");
            Outcome::Store(Entry::Empty)
        }
    }
}

pub(crate) fn decode(body: &[u8]) -> Option<RawWaveform> {
    if body.is_empty() || body.len() > MAX_BODY_BYTES {
        return None;
    }
    let wire: WireWaveform = serde_json::from_slice(body).ok()?;
    if wire.samples.is_empty() || wire.samples.len() > MAX_SAMPLES {
        return None;
    }
    let height = if wire.height.is_finite() && wire.height > 0.0 {
        wire.height
    } else {
        DEFAULT_HEIGHT
    };
    Some(RawWaveform {
        height,
        samples: wire.samples,
    })
}
