use sc_app::{App, Builder};
use sc_rpc::RpcError;

use crate::types::{METHOD_BARS, WaveformBars, WaveformBarsArgs};
use crate::waveform::Waveform;

pub(crate) fn register_methods(app: &mut Builder) {
    app.method(METHOD_BARS, bars);
}

async fn bars(app: App, args: WaveformBarsArgs) -> Result<Option<WaveformBars>, RpcError> {
    if args.count == 0 {
        return Ok(None);
    }
    let (url, duration_ms) = resolve(&app, &args);
    let Some(url) = url else {
        return Ok(None);
    };
    let waveform = app.state::<Waveform>();
    let count = args.count as usize;
    let out = if args.start_ms.is_some() || args.length_ms.is_some() {
        match (args.start_ms, args.length_ms, duration_ms) {
            (Some(start_ms), Some(length_ms), Some(duration_ms)) if duration_ms > 0 => {
                waveform
                    .bars_window(&url, count, start_ms, length_ms, duration_ms)
                    .await
            }
            _ => None,
        }
    } else {
        waveform.bars(&url, count).await
    };
    Ok(out)
}

fn resolve(app: &App, args: &WaveformBarsArgs) -> (Option<String>, Option<u32>) {
    let entity = args
        .urn
        .as_deref()
        .filter(|urn| !urn.trim().is_empty())
        .and_then(|urn| app.store().get(&format!("track:{urn}")));
    let url = args.url.clone().or_else(|| {
        entity
            .as_ref()
            .and_then(|item| item.value["waveform_url"].as_str())
            .map(str::to_owned)
    });
    let duration_ms = args.duration_ms.or_else(|| {
        entity
            .as_ref()
            .and_then(|item| item.value["duration"].as_u64())
            .and_then(|ms| u32::try_from(ms).ok())
    });
    (url, duration_ms)
}
