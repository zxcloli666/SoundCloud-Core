mod catalog;
mod custom;
mod driver;
mod error;
mod icon;
mod mask;
mod picture;
#[cfg(test)]
mod picture_tests;
mod render;
mod route;
mod rpc;
mod run;
mod types;

use std::sync::{Arc, Mutex, PoisonError};

use sc_app::Builder;
use sc_i18n::Lang;
use sc_settings::SettingsHandle;

use crate::icon::{Choice, Inner, Now};
use crate::render::{build_state, render};

pub use catalog::{CUSTOM, DEFAULT, preset_art, preset_id, preset_ids};
pub use driver::{AppIconDriver, Icon, NoopDriver};
pub use error::AppIconError;
pub use icon::AppIcon;
pub use picture::{APP_ICON_EXTENSIONS, MAX_BYTES, MAX_SIDE, STORED_SIZE, decode, encode, fit};
pub use types::{
    AppIconPersistence, AppIconPreset, AppIconState, AppIconTexts, IconRgba, ROUTE, STATE_KEY,
};

pub struct Deps {
    pub settings: SettingsHandle,
    pub driver: Arc<dyn AppIconDriver>,
}

pub fn register(app: &mut Builder, deps: Deps) -> AppIcon {
    let dir = app.config().data_dir.clone();
    let Deps { settings, driver } = deps;

    let mut stored = custom::load(&dir);
    if !driver.allows_custom() {
        stored = None;
    }
    let raw = settings.read(|settings| settings.app_icon.clone());
    let choice = startup_choice(&raw, stored.is_some());
    if choice.id() != raw {
        let result = settings.update(|settings| {
            choice.id().clone_into(&mut settings.app_icon);
            Ok(())
        });
        if let Err(error) = result {
            tracing::warn!(%error, "the app icon choice was not saved");
        }
    }
    if matches!(choice, Choice::Preset(_))
        && stored.take().is_some()
        && let Err(error) = custom::remove(&dir)
    {
        tracing::warn!(%error, "the unused custom icon was not removed");
    }

    let (image, png) = render(choice, stored.as_ref()).expect("the built-in icon art decodes");
    let lang = settings.read(|settings| Lang::parse(settings.language.code()));
    let slice = app.slice(
        STATE_KEY,
        build_state(
            choice,
            0,
            driver.allows_custom(),
            driver.persistence(),
            lang,
        ),
    );
    let changes = app.store().bus().subscribe();
    let inner = Arc::new(Inner {
        dir,
        settings,
        driver,
        picker: app.ports().picker.clone(),
        slice,
        runtime: app.runtime().clone(),
        gate: Arc::new(tokio::sync::Mutex::new(())),
        now: Mutex::new(Now {
            choice,
            version: 0,
            image,
            png,
            custom: stored.clone(),
        }),
        tasks: Mutex::new(Vec::new()),
    });

    let icon = AppIcon(inner);
    app.provide(icon.clone());
    app.route(ROUTE, route::serve);
    rpc::register_methods(app);
    let watcher = app
        .runtime()
        .spawn(run::run(Arc::downgrade(&icon.0), changes))
        .abort_handle();
    let restoring = app
        .runtime()
        .spawn(run::restore_weak(Arc::downgrade(&icon.0)))
        .abort_handle();
    let mut tasks = icon.0.tasks.lock().unwrap_or_else(PoisonError::into_inner);
    tasks.push(watcher);
    tasks.push(restoring);
    drop(tasks);
    icon
}

fn startup_choice(raw: &str, has_custom: bool) -> Choice {
    if let Some(id) = preset_id(raw) {
        return if id == DEFAULT && has_custom {
            Choice::Custom
        } else {
            Choice::Preset(id)
        };
    }
    if raw == CUSTOM && has_custom {
        Choice::Custom
    } else {
        Choice::Preset(DEFAULT)
    }
}
