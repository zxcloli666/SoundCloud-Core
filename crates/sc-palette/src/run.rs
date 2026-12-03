use std::sync::{Arc, Weak};

use sc_app::Change;
use sc_player::{NOW_KEY, QUEUE_KEY};
use tokio::sync::broadcast::{Receiver, error::RecvError};

use crate::palette::{Inner, Palette};
use crate::types::{CurrentPalette, art, cover_src};

#[derive(Default, PartialEq, Eq)]
struct Sources {
    cover: Option<String>,
    scene: Option<String>,
}

pub(crate) async fn run(weak: Weak<Inner>, mut bus: Receiver<Change>) {
    let mut last = Sources::default();
    if let Some(inner) = weak.upgrade() {
        sync(&Palette(inner), &mut last);
    } else {
        return;
    }
    loop {
        match bus.recv().await {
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
    palette.0.runtime.spawn(async move {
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
