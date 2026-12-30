use sc_app::{FileFilter, OpenSpec, PickKind, PickText, SaveSpec};
use sc_cache::{ExportEffects, ExportFormat};
use sc_rpc::RpcError;

use crate::export::SaveNames;
use crate::keys::ListKey;
use crate::library::Library;

impl Library {
    pub async fn export_pick(
        &self,
        key: ListKey,
        title: &str,
        format: ExportFormat,
        effects: Option<ExportEffects>,
        text: PickText,
    ) -> Result<bool, RpcError> {
        if self.export_running() {
            return Ok(false);
        }
        let spec = OpenSpec {
            kind: PickKind::Folder,
            title: text.title,
            filter: None,
            directory: None,
        };
        let Some(root) = self.0.picker.open(spec).await?.into_iter().next() else {
            return Ok(false);
        };
        Ok(self.export_collection_with_effects(key, title, format, &root, effects))
    }

    pub async fn export_tracks_pick(
        &self,
        scope: &str,
        title: &str,
        urns: Vec<String>,
        format: ExportFormat,
        effects: Option<ExportEffects>,
        text: PickText,
    ) -> Result<bool, RpcError> {
        if self.export_running() {
            return Ok(false);
        }
        let spec = OpenSpec {
            kind: PickKind::Folder,
            title: text.title,
            filter: None,
            directory: None,
        };
        let Some(root) = self.0.picker.open(spec).await?.into_iter().next() else {
            return Ok(false);
        };
        Ok(self.export_tracks(scope, title, urns, format, &root, effects))
    }

    pub async fn export_cached_pick(
        &self,
        title: &str,
        format: ExportFormat,
        effects: Option<ExportEffects>,
        text: PickText,
    ) -> Result<bool, RpcError> {
        if self.export_running() {
            return Ok(false);
        }
        let spec = OpenSpec {
            kind: PickKind::Folder,
            title: text.title,
            filter: None,
            directory: None,
        };
        let Some(root) = self.0.picker.open(spec).await?.into_iter().next() else {
            return Ok(false);
        };
        Ok(self.export_cached(title, format, &root, effects))
    }

    pub async fn save_track_pick(
        &self,
        urn: &str,
        effects: Option<ExportEffects>,
        text: PickText,
    ) -> Result<Option<String>, RpcError> {
        let names = self.names_for_save(urn)?;
        let extension = ExportFormat::M4a.extension();
        let spec = SaveSpec {
            title: text.title,
            name: names.audio,
            filter: Some(FileFilter::new(text.label, &[extension])),
            directory: None,
        };
        let Some(dest) = self.0.picker.save(spec).await? else {
            return Ok(None);
        };
        self.save_track_with_effects(urn, &dest, effects).await?;
        Ok(Some(dest.to_string_lossy().into_owned()))
    }

    pub async fn save_cover_pick(
        &self,
        urn: &str,
        text: PickText,
    ) -> Result<Option<String>, RpcError> {
        let names = self.names_for_save(urn)?;
        let (Some(name), Some(extension)) = (names.cover, names.cover_extension) else {
            return Err(RpcError::new("no_cover", format!("no cover for {urn}")));
        };
        let spec = SaveSpec {
            title: text.title,
            name,
            filter: Some(FileFilter::new(text.label, &[extension.as_str()])),
            directory: None,
        };
        let Some(dest) = self.0.picker.save(spec).await? else {
            return Ok(None);
        };
        self.save_cover(urn, &dest).await?;
        Ok(Some(dest.to_string_lossy().into_owned()))
    }

    fn names_for_save(&self, urn: &str) -> Result<SaveNames, RpcError> {
        self.save_names(urn)
            .ok_or_else(|| RpcError::new("unknown_track", format!("no track {urn}")))
    }
}
