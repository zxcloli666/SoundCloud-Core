use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use bytes::Bytes;
use image::RgbaImage;
use sc_app::{FileFilter, FilePicker, OpenSpec, PickKind, Slice};
use sc_i18n::{Lang, text};
use sc_settings::SettingsHandle;
use tokio::runtime::Handle;
use tokio::sync::Mutex as Gate;

use crate::catalog::{self, CUSTOM, DEFAULT};
use crate::custom::{self, Stored};
use crate::driver::AppIconDriver;
use crate::error::AppIconError;
use crate::picture;
use crate::render::{apply, build_state, render_and_apply};
use crate::types::{AppIconState, IconRgba};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choice {
    Preset(&'static str),
    Custom,
}

impl Choice {
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Preset(id) => id,
            Self::Custom => CUSTOM,
        }
    }
}

pub(crate) struct Now {
    pub choice: Choice,
    pub version: u32,
    pub image: Arc<RgbaImage>,
    pub png: Bytes,
    pub custom: Option<Stored>,
}

pub(crate) struct Inner {
    pub dir: PathBuf,
    pub settings: SettingsHandle,
    pub driver: Arc<dyn AppIconDriver>,
    pub picker: Arc<dyn FilePicker>,
    pub slice: Slice<AppIconState>,
    pub runtime: Handle,
    pub gate: Gate<()>,
    pub now: Mutex<Now>,
}

#[derive(Clone)]
pub struct AppIcon(pub(crate) Arc<Inner>);

impl AppIcon {
    pub fn state(&self) -> AppIconState {
        self.0.slice.get()
    }

    pub fn slice(&self) -> &Slice<AppIconState> {
        &self.0.slice
    }

    pub fn current_png(&self) -> Bytes {
        self.now(|now| now.png.clone())
    }

    pub fn icon_rgba(&self, size: u32) -> IconRgba {
        let image = self.now(|now| now.image.clone());
        let resized = picture::fit(&image, size);
        let (width, height) = resized.dimensions();
        IconRgba {
            rgba: resized.into_raw(),
            width,
            height,
        }
    }

    pub async fn set(&self, id: &str) -> Result<AppIconState, AppIconError> {
        let id = catalog::preset_id(id).ok_or(AppIconError::UnknownPreset)?;
        let _gate = self.0.gate.lock().await;
        self.drop_custom().await?;
        self.write_choice(id);
        self.reconcile(false).await?;
        Ok(self.state())
    }

    pub async fn reset(&self) -> Result<AppIconState, AppIconError> {
        self.set(DEFAULT).await
    }

    pub async fn pick(&self) -> Result<Option<AppIconState>, AppIconError> {
        if !self.0.driver.allows_custom() {
            return Err(AppIconError::CustomUnavailable);
        }
        let lang = self.lang();
        let spec = OpenSpec {
            kind: PickKind::File,
            title: Some(text(lang, "app_icon.pick_title")),
            filter: Some(FileFilter::new(
                Some(text(lang, "app_icon.pick_label")),
                &picture::APP_ICON_EXTENSIONS,
            )),
            directory: None,
        };
        let paths = self.0.picker.open(spec).await.map_err(AppIconError::Pick)?;
        let Some(path) = paths.into_iter().next() else {
            return Ok(None);
        };
        self.set_custom_from_path(&path).await.map(Some)
    }

    pub async fn set_custom_from_path(&self, path: &Path) -> Result<AppIconState, AppIconError> {
        if !self.0.driver.allows_custom() {
            return Err(AppIconError::CustomUnavailable);
        }
        let path = path.to_path_buf();
        let (image, png) = self.blocking(move || custom::read_picture(&path)).await?;
        let stored = Stored {
            image: Arc::new(image),
            png: Bytes::from(png),
        };
        let _gate = self.0.gate.lock().await;
        let unchanged = self.now(|now| {
            now.choice == Choice::Custom
                && now
                    .custom
                    .as_ref()
                    .is_some_and(|known| known.png == stored.png)
        });
        if unchanged {
            return Ok(self.state());
        }
        let dir = self.0.dir.clone();
        let png = stored.png.clone();
        self.blocking(move || custom::save(&dir, &png)).await?;
        self.0
            .now
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .custom = Some(stored);
        self.write_choice(CUSTOM);
        self.reconcile(true).await?;
        Ok(self.state())
    }

    pub(crate) async fn restore(&self) {
        let _gate = self.0.gate.lock().await;
        let (choice, image) = self.now(|now| (now.choice, now.image.clone()));
        let driver = self.0.driver.clone();
        let applied = self
            .blocking(move || {
                apply(choice, image, &*driver);
                Ok(())
            })
            .await;
        if let Err(error) = applied {
            tracing::warn!(%error, "the app icon was not restored");
        }
    }

    pub(crate) async fn refresh(&self) -> Result<(), AppIconError> {
        let _gate = self.0.gate.lock().await;
        self.reconcile(false).await
    }

    async fn drop_custom(&self) -> Result<(), AppIconError> {
        if self.now(|now| now.custom.is_none()) {
            return Ok(());
        }
        let dir = self.0.dir.clone();
        self.blocking(move || custom::remove(&dir)).await?;
        self.0
            .now
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .custom = None;
        Ok(())
    }

    fn write_choice(&self, id: &str) {
        let result = self.0.settings.update(|settings| {
            id.clone_into(&mut settings.app_icon);
            Ok(())
        });
        if let Err(error) = result {
            tracing::warn!(%error, "the app icon choice was not saved");
        }
    }

    async fn reconcile(&self, replaced: bool) -> Result<(), AppIconError> {
        let raw = self.0.settings.read(|settings| settings.app_icon.clone());
        let wanted = self.wanted(&raw);
        if wanted.id() != raw {
            self.write_choice(wanted.id());
        }
        if replaced || wanted != self.now(|now| now.choice) {
            let custom = self.now(|now| now.custom.clone());
            let driver = self.0.driver.clone();
            let (image, png) = self
                .blocking(move || render_and_apply(wanted, custom.as_ref(), &*driver))
                .await?;
            let mut now = self.0.now.lock().unwrap_or_else(PoisonError::into_inner);
            now.choice = wanted;
            now.version = now.version.wrapping_add(1);
            now.image = image;
            now.png = png;
        }
        self.publish();
        Ok(())
    }

    fn wanted(&self, raw: &str) -> Choice {
        if let Some(id) = catalog::preset_id(raw) {
            return Choice::Preset(id);
        }
        let custom = self.0.driver.allows_custom() && self.now(|now| now.custom.is_some());
        if raw == CUSTOM && custom {
            Choice::Custom
        } else {
            Choice::Preset(DEFAULT)
        }
    }

    pub(crate) fn publish(&self) {
        let lang = self.lang();
        let (choice, version) = self.now(|now| (now.choice, now.version));
        let next = build_state(choice, version, self.0.driver.allows_custom(), lang);
        if self.0.slice.read(|current| *current != next) {
            self.0.slice.set(next);
        }
    }

    fn lang(&self) -> Lang {
        let code = self.0.settings.read(|settings| settings.language.code());
        Lang::parse(code)
    }

    fn now<R>(&self, read: impl FnOnce(&Now) -> R) -> R {
        read(&self.0.now.lock().unwrap_or_else(PoisonError::into_inner))
    }

    async fn blocking<R: Send + 'static>(
        &self,
        work: impl FnOnce() -> Result<R, AppIconError> + Send + 'static,
    ) -> Result<R, AppIconError> {
        self.0
            .runtime
            .spawn_blocking(work)
            .await
            .map_err(|error| AppIconError::Io(error.to_string()))?
    }

    pub(crate) fn rpc_error(&self, error: AppIconError) -> sc_rpc::RpcError {
        error.into_rpc(self.lang())
    }
}
