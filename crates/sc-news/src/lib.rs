mod catalog;
mod legacy;

use std::sync::{Arc, Mutex, PoisonError, Weak};

use sc_app::{App, Builder, Change, Slice};
use sc_i18n::Lang;
use sc_rpc::RpcError;
use sc_settings::SettingsHandle;
use sc_store::{Doc, Error as StoreError, Migrations, Store};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use ts_rs::TS;

pub use catalog::{Catalog, DISCORD_NEWS_ID, NewsAccent, NewsDef, NewsItem, NewsState, SHOW_NEWS};

pub const STATE_KEY: &str = "news.state";

const DOC_NAME: &str = "news";
const DOC_VERSION: u32 = 1;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct NewsDoc {
    pub dismissed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct NewsDismiss {
    pub id: String,
}

struct Inner {
    doc: Doc<NewsDoc>,
    settings: SettingsHandle,
    catalog: Catalog,
    slice: Slice<NewsState>,
    lang: Mutex<Lang>,
}

#[derive(Clone)]
pub struct NewsHandle(Arc<Inner>);

pub fn register(
    app: &mut Builder,
    store: &Store,
    settings: SettingsHandle,
) -> Result<NewsHandle, StoreError> {
    register_with(app, store, settings, Catalog::default())
}

pub fn register_with(
    app: &mut Builder,
    store: &Store,
    settings: SettingsHandle,
    catalog: Catalog,
) -> Result<NewsHandle, StoreError> {
    let data_dir = app.config().data_dir.clone();
    let existed = store.root().join(format!("{DOC_NAME}.json")).exists();
    let doc = store.doc_with::<NewsDoc>(DOC_NAME, Migrations::new(DOC_VERSION))?;
    if !existed && let Some(imported) = legacy::import(&data_dir) {
        doc.set(imported);
    }
    let lang = read_lang(&settings);
    let initial = doc.read(|stored| catalog.render(lang, &stored.dismissed));
    let slice = app.slice(STATE_KEY, initial);
    let changes = app.store().bus().subscribe();
    let handle = NewsHandle(Arc::new(Inner {
        doc,
        settings,
        catalog,
        slice,
        lang: Mutex::new(lang),
    }));
    app.provide(handle.clone());
    app.method("news.dismiss", rpc_dismiss);
    app.runtime()
        .spawn(watch_language(Arc::downgrade(&handle.0), changes));
    Ok(handle)
}

impl NewsHandle {
    pub fn state(&self) -> NewsState {
        self.0.slice.get()
    }

    pub fn dismiss(&self, id: &str) {
        if id.is_empty() || !self.0.catalog.contains(id) {
            return;
        }
        if self
            .0
            .doc
            .read(|stored| stored.dismissed.iter().any(|item| item == id))
        {
            return;
        }
        let changed = self.0.doc.update(|stored| {
            if stored.dismissed.iter().any(|item| item == id) {
                return false;
            }
            stored.dismissed.push(id.to_string());
            true
        });
        if changed {
            self.republish(self.current_lang());
        }
    }

    pub async fn flush(&self) -> Result<(), StoreError> {
        self.0.doc.flush().await
    }

    fn current_lang(&self) -> Lang {
        *self.0.lang.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn on_settings_changed(&self) {
        let next = read_lang(&self.0.settings);
        let changed = {
            let mut lang = self.0.lang.lock().unwrap_or_else(PoisonError::into_inner);
            if *lang == next {
                false
            } else {
                *lang = next;
                true
            }
        };
        if changed {
            self.republish(next);
        }
    }

    fn republish(&self, lang: Lang) {
        let state = self
            .0
            .doc
            .read(|stored| self.0.catalog.render(lang, &stored.dismissed));
        self.0.slice.set(state);
    }
}

async fn rpc_dismiss(app: App, args: NewsDismiss) -> Result<(), RpcError> {
    app.state::<NewsHandle>().dismiss(&args.id);
    Ok(())
}

async fn watch_language(weak: Weak<Inner>, mut changes: Receiver<Change>) {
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
        NewsHandle(inner).on_settings_changed();
    }
}

fn read_lang(settings: &SettingsHandle) -> Lang {
    settings.read(|s| Lang::parse(s.language.code()))
}
