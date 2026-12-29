use std::path::Path;

use sc_settings::SettingsHandle;
use sc_sound::{Fx, Tracks};
use sc_store::{Doc, Error, Migrations, Store};

use crate::legacy;
use crate::sound::write_eq_settings;

const EFFECTS_DOC: &str = "effects";
const TRACKS_DOC: &str = "track_sound";
const DOC_VERSION: u32 = 1;

pub(crate) fn open(
    store: &Store,
    data_dir: &Path,
    settings: &SettingsHandle,
) -> Result<(Doc<Fx>, Doc<Tracks>), Error> {
    let fresh_effects = !exists(store, EFFECTS_DOC);
    let fresh_tracks = !exists(store, TRACKS_DOC);
    let effects = store.doc_with::<Fx>(EFFECTS_DOC, Migrations::new(DOC_VERSION))?;
    let tracks = store.doc_with::<Tracks>(TRACKS_DOC, Migrations::new(DOC_VERSION))?;
    if fresh_effects && let Some(fx) = legacy::import_effects(data_dir) {
        effects.set(fx);
    }
    if !fresh_tracks {
        return Ok((effects, tracks));
    }
    let Some(old) = legacy::import_track_sound(data_dir, effects.get()) else {
        return Ok((effects, tracks));
    };
    tracks.set(old.tracks);
    if fresh_effects && let Some(fx) = old.baseline_fx {
        effects.set(fx);
    }
    if let Some(eq) = old.baseline_eq {
        let restored = settings.update(|settings| {
            write_eq_settings(&eq, settings);
            Ok(())
        });
        if let Err(error) = restored {
            tracing::warn!(%error, "[Sound] the old global equalizer did not come back");
        }
    }
    Ok((effects, tracks))
}

fn exists(store: &Store, name: &str) -> bool {
    store.root().join(format!("{name}.json")).exists()
}
