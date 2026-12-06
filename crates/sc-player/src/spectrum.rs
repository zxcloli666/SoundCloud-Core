use bytes::Bytes;
use sc_app::{Builder, Stream};
use sc_audio::Engine;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;
use tokio::task::AbortHandle;

pub const SPECTRUM_STREAM: &str = "player.spectrum";

pub(crate) fn bind(app: &mut Builder, engine: &Engine) -> AbortHandle {
    let stream = app.stream(SPECTRUM_STREAM);
    let drawing = app.watch_drawing();
    app.runtime()
        .spawn(run(stream, engine.clone(), drawing))
        .abort_handle()
}

async fn run(stream: Stream, engine: Engine, mut drawing: watch::Receiver<bool>) {
    let mut listeners = stream.listeners();
    loop {
        while !(*listeners.borrow_and_update() > 0 && *drawing.borrow_and_update()) {
            let step = if !*drawing.borrow() {
                drawing.changed().await
            } else {
                tokio::select! {
                    res = listeners.changed() => res,
                    res = drawing.changed() => res,
                }
            };
            if step.is_err() {
                return;
            }
        }
        let mut frames = engine.subscribe_spectrum();
        loop {
            tokio::select! {
                biased;
                changed = drawing.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    if !*drawing.borrow_and_update() {
                        break;
                    }
                }
                changed = listeners.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    if *listeners.borrow_and_update() == 0 {
                        break;
                    }
                }
                frame = frames.recv() => match frame {
                    Ok(bins) => {
                        stream.publish(encode(&bins));
                    }
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return,
                },
            }
        }
    }
}

fn encode(bins: &[f32]) -> Bytes {
    bins.iter().flat_map(|bin| bin.to_le_bytes()).collect()
}
