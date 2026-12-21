mod index;
mod legacy;
mod merge;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use sc_app::Slice;
use sc_model::{Track, canonical_track_urn};
use sc_store::{Doc, Error, Migrations, Store};
use serde::Serialize;
use ts_rs::TS;

use crate::blocking::blocking;
use crate::cache::Cache;

pub(crate) use index::OfflineIndex;
pub use index::{CollectionKind, CollectionMeta, OfflineCollection, Place};

const DOC_NAME: &str = "offline";
const DOC_VERSION: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct OfflineView {
    pub liked_urns: Vec<String>,
    #[ts(type = "number | null")]
    pub updated_at: Option<u64>,
    pub cache_order: Vec<String>,
    pub pinned_urns: Vec<String>,
    pub collections: Vec<OfflineCollection>,
}

impl OfflineView {
    fn of(index: &OfflineIndex) -> Self {
        Self {
            liked_urns: index.liked_urns.clone(),
            updated_at: index.updated_at,
            cache_order: index.cache_order.clone(),
            pinned_urns: index.pinned_urns.clone(),
            collections: index.sorted_collections(),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Offline {
    doc: Doc<OfflineIndex>,
    view: Slice<OfflineView>,
}

pub(crate) fn open(store: &Store, data_dir: &Path) -> Result<Doc<OfflineIndex>, Error> {
    let existed = store.root().join(format!("{DOC_NAME}.json")).exists();
    let doc = store.doc_with::<OfflineIndex>(DOC_NAME, Migrations::new(DOC_VERSION))?;
    if !existed && let Some(imported) = legacy::import(data_dir) {
        doc.set(imported);
    }
    Ok(doc)
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

impl Offline {
    pub(crate) fn new(doc: Doc<OfflineIndex>, view: Slice<OfflineView>) -> Self {
        Self { doc, view }
    }

    pub(crate) fn initial(doc: &Doc<OfflineIndex>) -> OfflineView {
        doc.read(OfflineView::of)
    }

    fn edit<R>(&self, change: impl FnOnce(&mut OfflineIndex) -> R) -> R {
        let (out, view) = self.doc.update(|index| {
            let out = change(index);
            (out, OfflineView::of(index))
        });
        if self.view.read(|shown| *shown != view) {
            self.view.set(view);
        }
        out
    }

    pub(crate) fn remember_tracks(&self, tracks: Vec<Track>) {
        self.edit(|index| index.remember_tracks(tracks));
    }

    pub(crate) fn remember_liked_tracks(
        &self,
        tracks: Vec<Track>,
        complete: bool,
        confirmed_empty: bool,
    ) {
        self.edit(|index| index.remember_liked_tracks(tracks, complete, confirmed_empty, now_ms()));
    }

    pub(crate) fn remember_liked_urn(&self, urn: &str, track: Option<Track>) {
        self.edit(|index| index.remember_liked_urn(urn, track));
    }

    pub(crate) fn place_liked_urn(&self, urn: &str, place: &Place) {
        self.edit(|index| index.place_liked_urn(urn, place));
    }

    pub(crate) fn forget_liked_urn(&self, urn: &str) -> bool {
        self.edit(|index| {
            index.forget_liked_urn(urn);
            index.is_kept(urn)
        })
    }

    pub(crate) fn is_kept(&self, urn: &str) -> bool {
        self.doc.read(|index| index.is_kept(urn))
    }

    pub(crate) fn save_cache_order(&self, urns: Vec<String>) {
        self.edit(|index| index.cache_order = urns);
    }

    pub(crate) fn remember_pinned(&self, urn: &str) {
        self.edit(|index| index.remember_pinned(urn));
    }

    pub(crate) fn forget_pinned(&self, urn: &str) {
        self.edit(|index| index.forget_pinned(urn));
    }

    pub(crate) fn forget_all_pinned(&self) {
        self.edit(|index| index.pinned_urns.clear());
    }

    pub(crate) fn kept_urns(&self) -> Vec<String> {
        self.doc.read(OfflineIndex::kept_urns)
    }

    pub(crate) fn remember_collection(
        &self,
        scope: &str,
        meta: CollectionMeta,
        tracks: Vec<Track>,
    ) {
        self.edit(|index| index.remember_collection(scope, meta, tracks, now_ms()));
    }

    pub(crate) fn forget_collection(&self, scope: &str) -> Vec<String> {
        self.edit(|index| index.forget_collection(scope))
    }

    pub(crate) fn tracks_of(&self, urns: &[String]) -> Vec<Track> {
        self.doc.read(|index| index.tracks_of(urns))
    }

    pub(crate) fn liked_tracks(&self) -> Vec<Track> {
        self.doc.read(|index| index.tracks_of(&index.liked_urns))
    }
    pub(crate) fn track_of(&self, urn: &str) -> Option<Track> {
        self.doc.read(|index| index.tracks_by_urn.get(urn).cloned())
    }

    pub(crate) fn view(&self) -> OfflineView {
        self.view.get()
    }
}

impl Cache {
    pub fn offline_tracks(&self, urns: &[String]) -> Vec<Track> {
        self.offline.tracks_of(urns)
    }

    pub fn offline_track(&self, urn: &str) -> Option<Track> {
        self.offline.track_of(urn)
    }

    pub fn offline_liked_tracks(&self) -> Vec<Track> {
        self.offline.liked_tracks()
    }

    pub fn offline_save_order(&self, urns: Vec<String>) {
        self.offline.save_cache_order(urns);
    }

    pub fn offline_kept(&self) -> Vec<String> {
        self.offline.kept_urns()
    }

    pub fn offline_view(&self) -> OfflineView {
        self.offline.view()
    }

    pub fn offline_remember_tracks(&self, tracks: Vec<Track>) {
        self.offline.remember_tracks(tracks);
    }

    pub fn offline_remember_liked(
        &self,
        tracks: Vec<Track>,
        complete: bool,
        confirmed_empty: bool,
    ) {
        self.offline
            .remember_liked_tracks(tracks, complete, confirmed_empty);
    }

    pub fn offline_remember_liked_urn(&self, urn: &str, track: Option<Track>) {
        self.offline.remember_liked_urn(urn, track);
    }

    pub fn offline_place_liked(&self, urn: &str, place: &Place) {
        self.offline.place_liked_urn(urn, place);
    }

    pub async fn offline_forget_liked(&self, urn: &str) -> bool {
        let kept = self.offline.forget_liked_urn(urn);
        if kept {
            return false;
        }
        let Some(canonical) = canonical_track_urn(urn) else {
            return false;
        };
        if canonical != urn && self.offline.is_kept(&canonical) {
            return false;
        }
        let cache = self.clone();
        blocking(move || cache.demote_from_liked(&canonical))
            .await
            .unwrap_or(false)
    }

    pub fn offline_remember_collection(
        &self,
        scope: &str,
        meta: CollectionMeta,
        tracks: Vec<Track>,
    ) {
        self.offline.remember_collection(scope, meta, tracks);
    }
}
