use std::path::Path;

use sc_cache::{ExportEffects, ExportFormat, ExportTags};
use sc_model::Track;
use sc_rpc::RpcError;
use serde::Serialize;
use ts_rs::TS;

use crate::export::names::sanitize_filename;
use crate::export::{cover_source, label_of};
use crate::library::Library;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct SaveNames {
    pub audio: String,
    pub cover: Option<String>,
    pub cover_extension: Option<String>,
}

impl Library {
    fn track_for_save(&self, urn: &str) -> Option<Track> {
        self.0
            .entities
            .track(urn)
            .or_else(|| self.0.cache.offline_track(urn))
    }

    pub fn save_names(&self, urn: &str) -> Option<SaveNames> {
        let track = self.track_for_save(urn)?;
        let (artist, title) = label_of(&track);
        let stem = sanitize_filename(&format!("{artist} - {title}"));
        let extension = track.artwork_url.as_deref().map(artwork_extension);
        Some(SaveNames {
            audio: format!("{stem}.{}", ExportFormat::M4a.extension()),
            cover: extension
                .as_ref()
                .map(|extension| format!("{stem}.{extension}")),
            cover_extension: extension,
        })
    }

    pub async fn save_track(&self, urn: &str, dest: &Path) -> Result<(), RpcError> {
        self.save_track_with_effects(urn, dest, None).await
    }

    pub async fn save_track_with_effects(
        &self,
        urn: &str,
        dest: &Path,
        effects: Option<ExportEffects>,
    ) -> Result<(), RpcError> {
        let track = self
            .track_for_save(urn)
            .ok_or_else(|| RpcError::new("unknown_track", format!("no track {urn}")))?;
        let (artist, title) = label_of(&track);
        let tags = ExportTags {
            title: Some(title),
            artist: Some(artist),
            track: None,
        };
        self.0
            .cache
            .export_track_with_effects(
                self.cache_request(&track),
                dest,
                cover_source(&track),
                ExportFormat::M4a,
                &tags,
                effects,
            )
            .await
            .map_err(|error| RpcError::new("save_failed", error))
    }

    pub async fn save_cover(&self, urn: &str, dest: &Path) -> Result<(), RpcError> {
        let artwork = self
            .track_for_save(urn)
            .and_then(|track| track.artwork_url)
            .filter(|url| !url.is_empty())
            .ok_or_else(|| RpcError::new("no_cover", format!("no cover for {urn}")))?;
        let urls = [
            artwork.replace("-large", "-original"),
            artwork.replace("-large", "-t500x500"),
        ];
        self.0
            .cache
            .save_cover(&urls, dest)
            .await
            .map_err(|error| RpcError::new("save_failed", error))
    }
}

fn artwork_extension(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.')
        .map(|(_, extension)| extension)
        .filter(|extension| {
            !extension.is_empty() && extension.chars().all(|c| c.is_alphanumeric() || c == '_')
        })
        .unwrap_or("jpg")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_keeps_the_extension_of_its_link() {
        assert_eq!(
            artwork_extension("https://i1.sndcdn.com/a-large.png?x=1"),
            "png"
        );
        assert_eq!(
            artwork_extension("https://i1.sndcdn.com/artworks-large.jpg"),
            "jpg"
        );
        assert_eq!(artwork_extension("https://example.com/cover"), "jpg");
    }
}
