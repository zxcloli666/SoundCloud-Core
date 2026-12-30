use std::collections::BTreeSet;

use crate::cache::Cache;
use crate::meta::read_meta;
use crate::names::{filename_to_urn, is_audio_cache_file};
use crate::types::Saved;

fn urns_in(dir: &std::path::Path, only_liked: bool, out: &mut BTreeSet<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !is_audio_cache_file(&path) {
            continue;
        }
        if only_liked && !read_meta(&path).is_some_and(|meta| meta.liked) {
            continue;
        }
        if let Some(urn) = filename_to_urn(&entry.file_name().to_string_lossy()) {
            out.insert(urn);
        }
    }
}

impl Cache {
    pub(crate) fn saved_urns(&self) -> Vec<String> {
        let mut urns = BTreeSet::new();
        urns_in(&self.roots.liked, false, &mut urns);
        urns_in(&self.roots.audio, true, &mut urns);
        urns_in(&self.roots.incoming, true, &mut urns);
        urns.into_iter().collect()
    }

    pub fn cached_urns(&self) -> Vec<String> {
        let mut urns = BTreeSet::new();
        urns_in(&self.roots.liked, false, &mut urns);
        urns_in(&self.roots.audio, false, &mut urns);
        urns_in(&self.roots.incoming, false, &mut urns);
        let order = self.offline_view().cache_order;
        let mut ordered = Vec::with_capacity(urns.len());
        for urn in order {
            if urns.remove(&urn) {
                ordered.push(urn);
            }
        }
        ordered.extend(urns);
        ordered
    }

    pub fn refresh_saved(&self) {
        let urns = self.saved_urns();
        self.saved.set_if_changed(Saved { urns });
        self.refresh_forge();
    }

    pub(crate) fn refresh_forge(&self) {
        self.forge.set_if_changed(self.transcode_status());
    }
}
