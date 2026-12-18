use std::sync::{Arc, PoisonError, Weak};

use sc_app::Change;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;

use crate::error::AppIconError;
use crate::icon::{AppIcon, Inner};
use crate::render::{apply_best_effort, render_and_apply};

pub(crate) async fn run(weak: Weak<Inner>, mut changes: Receiver<Change>) {
    loop {
        match changes.recv().await {
            Ok(Change::Slice(slice)) if &*slice.key == sc_settings::SLICE_KEY => {}
            Err(RecvError::Lagged(_)) => {}
            Ok(_) => continue,
            Err(RecvError::Closed) => return,
        }
        if weak.strong_count() == 0 {
            return;
        }
        if let Err(error) = refresh_weak(&weak).await {
            tracing::warn!(%error, "the app icon was not refreshed");
        }
    }
}

pub(crate) async fn restore_weak(weak: Weak<Inner>) {
    let gate = {
        let Some(inner) = weak.upgrade() else { return };
        Arc::clone(&inner.gate)
    };
    let _gate = gate.lock().await;
    let (choice, image, driver, runtime) = {
        let Some(inner) = weak.upgrade() else { return };
        let icon = AppIcon(inner);
        let (choice, image) = icon.now(|now| (now.choice, now.image.clone()));
        (choice, image, icon.0.driver.clone(), icon.0.runtime.clone())
    };
    let applied = runtime
        .spawn_blocking(move || apply_best_effort(choice, image, &*driver))
        .await;
    if let Err(error) = applied {
        tracing::warn!(%error, "the app icon was not restored");
    }
    if let Some(inner) = weak.upgrade() {
        AppIcon(inner).publish();
    }
}

async fn refresh_weak(weak: &Weak<Inner>) -> Result<(), AppIconError> {
    let gate = {
        let Some(inner) = weak.upgrade() else {
            return Ok(());
        };
        Arc::clone(&inner.gate)
    };
    let _gate = gate.lock().await;
    let work = {
        let Some(inner) = weak.upgrade() else {
            return Ok(());
        };
        let icon = AppIcon(inner);
        let raw = icon.0.settings.read(|settings| settings.app_icon.clone());
        let wanted = icon.wanted(&raw);
        if wanted.id() != raw {
            icon.write_choice(wanted.id());
        }
        if wanted != icon.now(|now| now.choice) {
            let custom = icon.now(|now| now.custom.clone());
            Some((
                wanted,
                custom,
                icon.0.driver.clone(),
                icon.0.runtime.clone(),
            ))
        } else {
            icon.publish();
            None
        }
    };
    if let Some((wanted, custom, driver, runtime)) = work {
        let (image, png) = runtime
            .spawn_blocking(move || render_and_apply(wanted, custom.as_ref(), &*driver))
            .await
            .map_err(|error| AppIconError::Io(error.to_string()))??;
        let Some(inner) = weak.upgrade() else {
            return Ok(());
        };
        let icon = AppIcon(inner);
        {
            let mut now = icon.0.now.lock().unwrap_or_else(PoisonError::into_inner);
            now.choice = wanted;
            now.version = now.version.wrapping_add(1);
            now.image = image;
            now.png = png;
        }
        icon.publish();
    }
    Ok(())
}
