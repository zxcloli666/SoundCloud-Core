use bytes::Bytes;
use sc_app::{Builder, Stream};
use sc_audio::Engine;
use tokio::sync::broadcast::error::RecvError;
use tokio::task::AbortHandle;

pub const SPECTRUM_STREAM: &str = "player.spectrum";

pub(crate) fn bind(app: &mut Builder, engine: &Engine) -> AbortHandle {
    let stream = app.stream(SPECTRUM_STREAM);
    app.runtime()
        .spawn(run(stream, engine.clone()))
        .abort_handle()
}

async fn run(stream: Stream, engine: Engine) {
    let mut listeners = stream.listeners();
    loop {
        if listeners.wait_for(|count| *count > 0).await.is_err() {
            return;
        }
        let mut frames = engine.subscribe_spectrum();
        loop {
            tokio::select! {
                frame = frames.recv() => match frame {
                    Ok(bins) => stream.publish(encode(&bins)),
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return,
                },
                idle = listeners.wait_for(|count| *count == 0) => {
                    if idle.is_err() {
                        return;
                    }
                    break;
                }
            }
        }
    }
}

fn encode(bins: &[f32]) -> Bytes {
    bins.iter().flat_map(|bin| bin.to_le_bytes()).collect()
}
