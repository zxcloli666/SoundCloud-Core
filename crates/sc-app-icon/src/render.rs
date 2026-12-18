use std::sync::Arc;

use bytes::Bytes;
use image::RgbaImage;
use sc_i18n::{Lang, text};

use crate::catalog;
use crate::custom::Stored;
use crate::driver::{AppIconDriver, Icon};
use crate::error::AppIconError;
use crate::icon::Choice;
use crate::picture;
use crate::types::{AppIconPersistence, AppIconPreset, AppIconState, AppIconTexts};

pub(crate) fn build_state(
    choice: Choice,
    version: u32,
    custom_allowed: bool,
    persistence: AppIconPersistence,
    lang: Lang,
) -> AppIconState {
    AppIconState {
        choice: choice.id().to_owned(),
        version,
        custom_allowed,
        persistence,
        presets: catalog::preset_ids()
            .map(|id| AppIconPreset {
                id: id.to_owned(),
                name: text(lang, &format!("app_icon.name_{id}")),
            })
            .collect(),
        texts: AppIconTexts {
            title: text(lang, "app_icon.title"),
            desc: text(lang, "app_icon.desc"),
            dock: text(lang, "app_icon.dock"),
            sandbox: text(lang, "app_icon.sandbox"),
            custom: text(lang, "app_icon.custom"),
            pick: text(lang, "app_icon.pick"),
            reset: text(lang, "app_icon.reset"),
        },
    }
}

pub(crate) fn render(
    choice: Choice,
    custom: Option<&Stored>,
) -> Result<(Arc<RgbaImage>, Bytes), AppIconError> {
    match (choice, custom) {
        (Choice::Custom, Some(stored)) => Ok((stored.image.clone(), stored.png.clone())),
        (Choice::Preset(id), _) => {
            let art = catalog::preset_art(id).ok_or(AppIconError::UnknownPreset)?;
            let image = picture::decode(art)?;
            let png = picture::encode(&image)?;
            Ok((Arc::new(image), Bytes::from(png)))
        }
        (Choice::Custom, None) => Err(AppIconError::CustomUnavailable),
    }
}

pub(crate) fn apply_icon(
    choice: Choice,
    image: Arc<RgbaImage>,
    driver: &dyn AppIconDriver,
) -> Result<(), AppIconError> {
    let icon = match choice {
        Choice::Preset(id) => Icon::Preset { id, image },
        Choice::Custom => Icon::Custom { image },
    };
    driver.apply(&icon).map_err(|error| {
        tracing::warn!(%error, choice = choice.id(), "the app icon was not applied");
        AppIconError::Apply(error)
    })
}

pub(crate) fn apply_best_effort(choice: Choice, image: Arc<RgbaImage>, driver: &dyn AppIconDriver) {
    let _ = apply_icon(choice, image, driver);
}

pub(crate) fn render_and_apply(
    choice: Choice,
    custom: Option<&Stored>,
    driver: &dyn AppIconDriver,
) -> Result<(Arc<RgbaImage>, Bytes), AppIconError> {
    let (image, png) = render(choice, custom)?;
    apply_icon(choice, image.clone(), driver)?;
    Ok((image, png))
}
