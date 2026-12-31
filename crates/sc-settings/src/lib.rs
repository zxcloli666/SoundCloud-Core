mod eq;
pub mod legacy;
mod limits;
mod normalize;
mod patch;
mod rpc;
mod types;
pub mod wave;

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use sc_app::{Builder, Slice};
use sc_store::{Doc, Error as StoreError, Migrations, Store};

pub use eq::{
    EQ_BAND_COUNT, EQ_CUSTOM_PRESET_LIMIT, EQ_FREQUENCIES, EQ_MAX_GAIN, EQ_MIN_GAIN, EQ_PREAMP_MAX,
    EQ_PREAMP_MIN, EQ_PRESET_NAME_MAX, EQ_PRESETS, EqBuiltinPreset, keep_custom_preset,
};
pub use limits::{AUDIO_CACHE_OFF, AUDIO_CACHE_STEPS, CACHE_UNLIMITED, IMAGE_CACHE_STEPS};
pub use patch::{merge_patch, reset_keys, to_map};
pub use types::{
    CROSSFADE_MAX_SEC, CrossfadeCurve, EqCustomPreset, Language, LyricsHighlight, PlaylistPlace,
    RoomAccess, RoomCrossfade, SearchPlayback, Settings, SkipStuckAfterSec, StreamQuality,
    TRACK_TRIM_MIN_MS, TrackSort, TrackTrim, VideoKind, VideoPlace, WavePreset, WaveSeedItem,
    YmImportOrder,
};
pub use wave::{
    WAVE_CLUSTER_MAX, WAVE_PRESET_LIMIT, WAVE_PRESET_NAME_MAX, WAVE_SEED_LIMIT, WAVE_VIBE_MAX,
};

pub const SLICE_KEY: &str = "settings.core";

const DOC_NAME: &str = "settings";
const DOC_VERSION: u32 = 1;
const LEGACY_FILE: &str = "sc-settings.json";

pub fn open(
    store: &Store,
    legacy_path: Option<&Path>,
    system_locale: Option<&str>,
) -> Result<Doc<Settings>, StoreError> {
    let doc_path = store.root().join(format!("{DOC_NAME}.json"));
    let existed = doc_path.exists();
    let doc = store.doc_with::<Settings>(DOC_NAME, Migrations::new(DOC_VERSION))?;
    if !existed {
        let default_language = system_locale
            .map(Language::parse_lossy)
            .unwrap_or(Language::En);
        if let Some(imported) =
            legacy_path.and_then(|path| legacy::import_core(path, default_language))
        {
            doc.set(imported);
        } else if system_locale.is_some() {
            doc.set(Settings {
                language: default_language,
                ..Settings::default()
            });
        }
    }
    Ok(doc)
}

#[derive(Clone)]
pub struct SettingsHandle {
    doc: Doc<Settings>,
    slice: Slice<Settings>,
    write_lock: Arc<Mutex<()>>,
}

impl SettingsHandle {
    fn new(doc: Doc<Settings>, slice: Slice<Settings>) -> Self {
        Self {
            doc,
            slice,
            write_lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn get(&self) -> Settings {
        self.doc.get()
    }

    pub fn read<R>(&self, f: impl FnOnce(&Settings) -> R) -> R {
        self.doc.read(f)
    }

    pub fn doc(&self) -> &Doc<Settings> {
        &self.doc
    }

    pub fn slice(&self) -> &Slice<Settings> {
        &self.slice
    }

    pub async fn flush(&self) -> Result<(), StoreError> {
        self.doc.flush().await
    }

    pub fn update<R>(
        &self,
        change: impl FnOnce(&mut Settings) -> Result<R, String>,
    ) -> Result<(R, Settings), String> {
        self.mutate(|settings| {
            let out = change(settings)?;
            normalize::normalize(settings);
            Ok(out)
        })
    }

    pub(crate) fn mutate<R, E>(
        &self,
        f: impl FnOnce(&mut Settings) -> Result<R, E>,
    ) -> Result<(R, Settings), E> {
        let _guard = self
            .write_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let current = self.doc.get();
        let mut next = current.clone();
        let out = f(&mut next)?;
        if next != current {
            self.doc.set(next.clone());
            self.slice.set(next.clone());
        }
        Ok((out, next))
    }
}

pub fn register(
    app: &mut Builder,
    store: &Store,
    system_locale: Option<&str>,
) -> Result<SettingsHandle, StoreError> {
    let legacy_path = app.config().data_dir.join(LEGACY_FILE);
    let doc = open(store, Some(&legacy_path), system_locale)?;
    let slice = app.slice(SLICE_KEY, doc.get());
    let handle = SettingsHandle::new(doc, slice);
    app.provide(handle.clone());
    rpc::register_methods(app);
    Ok(handle)
}
