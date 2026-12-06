use std::sync::{Arc, Weak};

use sc_app::{Change, Store};
use sc_player::{NOW_KEY, QUEUE_KEY};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;

use crate::palette::{Inner, Palette};
use crate::types::{CurrentPalette, art, cover_src};

#[derive(Default, PartialEq, Eq)]
struct Sources {
    cover: Option<String>,
    scene: Option<String>,
}

pub(crate) async fn run(weak: Weak<Inner>, store: Store, mut drawing: watch::Receiver<bool>) {
    let mut last = Sources::default();
    loop {
        if !*drawing.borrow_and_update() && drawing.wait_for(|&shown| shown).await.is_err() {
            return;
        }
        let mut bus = store.bus().subscribe();
        let Some(inner) = weak.upgrade() else {
            return;
        };
        sync(&Palette(inner), &mut last);
        loop {
            tokio::select! {
                change = bus.recv() => match change {
                    Ok(Change::Slice(slice)) => {
                        if matches!(&*slice.key, NOW_KEY | QUEUE_KEY) {
                            let Some(inner) = weak.upgrade() else {
                                return;
                            };
                            sync(&Palette(inner), &mut last);
                        }
                    }
                    Ok(Change::Event(_)) => {}
                    Err(RecvError::Lagged(_)) => {
                        let Some(inner) = weak.upgrade() else {
                            return;
                        };
                        sync(&Palette(inner), &mut last);
                    }
                    Err(RecvError::Closed) => return,
                },
                hidden = drawing.wait_for(|&shown| !shown) => {
                    if hidden.is_err() {
                        return;
                    }
                    if let Some(inner) = weak.upgrade()
                        && Palette(inner).cancel_pending()
                    {
                        last = Sources::default();
                    }
                    break;
                }
            }
        }
    }
}

fn sync(palette: &Palette, last: &mut Sources) {
    let next = sources(palette);
    if next == *last {
        return;
    }
    *last = next;
    if last.cover.is_none() && last.scene.is_none() {
        palette.advance(true);
        return;
    }
    let cover_url = last.cover.clone();
    let scene_url = last.scene.clone();
    let seq = palette.advance(false);
    let weak = Arc::downgrade(&palette.0);
    let handle = palette.0.runtime.spawn(async move {
        let Some(task) = weak.upgrade().map(Palette) else {
            return;
        };
        let (cover, scene) = match (cover_url.as_deref(), scene_url.as_deref()) {
            (Some(c), Some(s)) if c == s => task.load_both(c).await,
            (c, s) => tokio::join!(
                async {
                    match c {
                        Some(url) => task.cover_exact(url).await,
                        None => None,
                    }
                },
                async {
                    match s {
                        Some(url) => task.scene_exact(url).await,
                        None => None,
                    }
                },
            ),
        };
        let next = if cover.is_some() || scene.is_some() {
            Some(CurrentPalette {
                cover_url: cover.as_ref().and(cover_url),
                cover,
                scene_url: scene.as_ref().and(scene_url),
                scene,
            })
        } else {
            None
        };
        task.commit(seq, next);
    });
    palette.track_inflight(seq, handle.abort_handle());
}

fn sources(palette: &Palette) -> Sources {
    let Some(track) = palette.0.player.current() else {
        return Sources::default();
    };
    let cover = cover_src(track.artwork_url.as_deref());
    let scene = art(track.artwork_url.as_deref(), "t500x500")
        .or_else(|| art(track.user.avatar_url.as_deref(), "t500x500"));
    Sources { cover, scene }
}
