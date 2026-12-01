use std::sync::Weak;

use sc_app::Change;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;

use crate::icon::{AppIcon, Inner};

pub(crate) async fn run(weak: Weak<Inner>, mut changes: Receiver<Change>) {
    loop {
        match changes.recv().await {
            Ok(Change::Slice(slice)) if &*slice.key == sc_settings::SLICE_KEY => {}
            Err(RecvError::Lagged(_)) => {}
            Ok(_) => continue,
            Err(RecvError::Closed) => return,
        }
        let Some(inner) = weak.upgrade() else {
            return;
        };
        if let Err(error) = AppIcon(inner).refresh().await {
            tracing::warn!(%error, "the app icon was not refreshed");
        }
    }
}
