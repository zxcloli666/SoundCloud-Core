use std::collections::HashSet;
use std::path::PathBuf;

use sc_api::ApiError;
use sc_cache::{ExportEffects, ExportFormat, ExportTags, renumber};
use sc_model::Track;

use crate::export::names::numbered_file_names;
use crate::export::{label_of, playable};
use crate::items::Item;
use crate::keys::ListKey;
use crate::library::Library;

pub(super) struct Plan {
    pub tracks: Vec<Track>,
    pub tags: Vec<ExportTags>,
    pub names: Vec<String>,
    pub dir: PathBuf,
    pub format: ExportFormat,
    pub effects: Option<ExportEffects>,
}

pub(super) enum ExportSource {
    Collection(ListKey),
    Tracks(Vec<String>),
    Cached,
}

impl Library {
    pub(super) async fn build_export_plan(
        &self,
        source: ExportSource,
        dir: PathBuf,
        format: ExportFormat,
        effects: Option<ExportEffects>,
    ) -> Result<Plan, String> {
        let raw_tracks = match source {
            ExportSource::Collection(key) => self
                .collect_tracks(&key)
                .await
                .map_err(|error| error.to_string())?,
            ExportSource::Tracks(urns) => self.resolve_export_tracks(&urns),
            ExportSource::Cached => {
                let urns = self.0.cache.cached_urns();
                self.resolve_export_tracks(&urns)
            }
        };
        let mut seen = HashSet::new();
        let tracks: Vec<Track> = raw_tracks
            .into_iter()
            .filter(|track| playable(track) && seen.insert(track.urn.clone()))
            .collect();
        let count = tracks.len();
        let tags: Vec<ExportTags> = tracks
            .iter()
            .enumerate()
            .map(|(index, track)| {
                let (artist, title) = label_of(track);
                ExportTags {
                    title: Some(title),
                    artist: Some(artist),
                    track: Some(format!("{}/{count}", index + 1)),
                }
            })
            .collect();
        let stems: Vec<String> = tags
            .iter()
            .map(|tag| {
                let artist = tag.artist.as_deref().unwrap_or_default();
                let title = tag.title.as_deref().unwrap_or_default();
                format!("{artist} - {title}")
            })
            .collect();
        let names = numbered_file_names(&stems, format.extension());
        let (target, files) = (dir.clone(), names.clone());
        tokio::task::spawn_blocking(move || renumber(&target, &files))
            .await
            .map_err(|error| error.to_string())?;
        Ok(Plan {
            tracks,
            tags,
            names,
            dir,
            format,
            effects,
        })
    }

    fn resolve_export_tracks(&self, urns: &[String]) -> Vec<Track> {
        urns.iter()
            .filter_map(|urn| {
                self.0
                    .entities
                    .track(urn)
                    .or_else(|| self.0.cache.offline_track(urn))
            })
            .collect()
    }

    pub async fn collect_tracks(&self, key: &ListKey) -> Result<Vec<Track>, ApiError> {
        if *key == ListKey::Likes {
            return Ok(self.all_liked().await?.tracks.to_vec());
        }
        let plan = key.plan();
        let mut tracks = Vec::new();
        let mut at = None;
        loop {
            let page = self.page(key, &plan, at.as_ref()).await?;
            for item in &page.items {
                if let Item::Track(track) = item {
                    tracks.push(self.0.entities.put_track(track));
                }
            }
            at = page.next;
            if at.is_none() {
                return Ok(tracks);
            }
        }
    }
}
