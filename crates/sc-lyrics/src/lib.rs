mod active;
mod align;
mod args;
mod comments;
mod content;
mod display;
mod edit;
mod find;
mod legacy;
mod load;
mod lyrics;
mod offsets;
mod own;
mod own_sync;
mod own_text;
mod own_words;
mod parse;
mod rpc;
mod run;
mod stamp;
mod tick;
mod timeline;
mod timing;
mod view;
mod wire;
mod yaml;

#[cfg(test)]
mod display_tests;
#[cfg(test)]
mod offsets_tests;
#[cfg(test)]
mod own_text_tests;
#[cfg(test)]
mod parse_tests;
#[cfg(test)]
mod yaml_tests;

use std::sync::{Arc, Mutex};

use sc_api::Api;
use sc_app::Builder;
use sc_auth::Auth;
use sc_library::Library;
use sc_player::Player;
use sc_settings::SettingsHandle;
use sc_store::{Error as StoreError, Migrations, Store};
use std::time::Duration;
use tokio::sync::{Notify, watch};

use crate::lyrics::{Inner, State};
use crate::offsets::Offsets;
use crate::own::OwnDoc;

pub use args::{
    LyricsFindQuery, LyricsFindUse, LyricsOffsetSet, LyricsOffsetStep, LyricsPaste, LyricsSwitch,
    LyricsText, LyricsUrn,
};
pub use display::progress;
pub use lyrics::Lyrics;
pub use offsets::{OFFSET_KEEP, OFFSET_MAX, OFFSET_STEP, clamp_offset, step_offset};
pub use own::OwnInput;
pub use own_text::{
    MAX_BYTES as OWN_LYRICS_MAX_BYTES, MAX_WORDS_BYTES as OWN_WORDS_MAX_BYTES, strip_word_tags,
};
pub use timing::Timing;
pub use view::{
    ACTIVE_KEY, COMMENTS_KEY, CommentsTimeline, EditTab, FAMILY, FIND_KEY, FindPick, FindView,
    LyricLine, LyricsActive, LyricsEntry, LyricsNotice, LyricsStatus, Mark, NOTICE_EVENT, OwnCheck,
    OwnKind, Span,
};
pub use wire::{AlignStatus, Source};

const OFFSET_DOC: &str = "lyrics_offset";
const OWN_DOC: &str = "own_lyrics";
const DOC_VERSION: u32 = 1;

pub struct Parts {
    pub api: Api,
    pub auth: Auth,
    pub player: Player,
    pub settings: SettingsHandle,
    pub library: Library,
    pub timing: Timing,
}

pub fn register(app: &mut Builder, store: &Store, parts: Parts) -> Result<Lyrics, StoreError> {
    let data_dir = app.config().data_dir.clone();
    let offsets = open_doc::<Offsets>(store, OFFSET_DOC, || legacy::import_offsets(&data_dir))?;
    let eager = store.clone().with_throttle(Duration::ZERO);
    let own = open_doc::<OwnDoc>(&eager, OWN_DOC, || legacy::import_own(&data_dir))?;
    let drawing = app.watch_drawing();
    let inner = Inner {
        state: Mutex::new(State::default()),
        api: parts.api,
        auth: parts.auth,
        player: parts.player,
        settings: parts.settings,
        library: parts.library,
        store: app.store().clone(),
        runtime: app.runtime().clone(),
        timing: parts.timing,
        offsets,
        own,
        entries: app.family(FAMILY),
        active: app.slice(ACTIVE_KEY, LyricsActive::default()),
        comments: app.slice(COMMENTS_KEY, CommentsTimeline::default()),
        find: app.slice(FIND_KEY, FindView::default()),
        notice: app.event(NOTICE_EVENT),
        discord: watch::Sender::new(None),
        drawing: drawing.clone(),
        wake: Arc::new(Notify::new()),
    };
    let lyrics = Lyrics(Arc::new(inner));
    let auth = lyrics.0.auth.subscribe();
    let hosts = lyrics.0.api.hosts();
    let wake = lyrics.0.wake.clone();
    app.provide(lyrics.clone());
    rpc::register_methods(app);
    app.runtime()
        .spawn(run::run(lyrics.weak(), wake, auth, hosts, drawing));
    Ok(lyrics)
}

fn open_doc<T>(
    store: &Store,
    name: &str,
    legacy: impl FnOnce() -> Option<T>,
) -> Result<sc_store::Doc<T>, StoreError>
where
    T: Default + serde::Serialize + serde::de::DeserializeOwned + Send + Sync + 'static,
{
    let existed = store.root().join(format!("{name}.json")).exists();
    let doc = store.doc_with::<T>(name, Migrations::new(DOC_VERSION))?;
    if !existed && let Some(imported) = legacy() {
        doc.set(imported);
    }
    Ok(doc)
}
