use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::audio::is_m4a;
use crate::cache::Cache;
use crate::ports::ExportJob;
use crate::request::Request;
use crate::sync::lock;
use crate::types::{ExportEffects, ExportFormat, ExportOptions, ExportOutcome, ExportTags};

const MAX_COVER_BYTES: usize = 8 * 1024 * 1024;
const CLEAN_WAIT_STEPS: u32 = 150;
const CLEAN_WAIT_STEP: Duration = Duration::from_millis(200);

pub(crate) fn plain_file_name(name: &str) -> Option<&str> {
    let trimmed = name.trim();
    let bad = trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains(['/', '\\', ':'])
        || trimmed.chars().any(char::is_control);
    if bad
        || Path::new(trimmed)
            .file_name()
            .and_then(|name| name.to_str())
            != Some(trimmed)
    {
        return None;
    }
    Some(trimmed)
}

pub(crate) struct ExportHold {
    cache: Cache,
    urn: String,
}

impl Drop for ExportHold {
    fn drop(&mut self) {
        let mut exporting = lock(&self.cache.exporting);
        let remaining = exporting.get_mut(&self.urn).map(|count| {
            *count -= 1;
            *count
        });
        if remaining == Some(0) {
            exporting.remove(&self.urn);
        }
    }
}

impl Cache {
    pub(crate) fn hold_for_export(&self, urn: &str) -> ExportHold {
        *lock(&self.exporting).entry(urn.to_string()).or_default() += 1;
        ExportHold {
            cache: self.clone(),
            urn: urn.to_string(),
        }
    }

    pub(crate) fn exporting_urns(&self) -> HashSet<String> {
        lock(&self.exporting).keys().cloned().collect()
    }

    async fn ensure_clean_for_export(&self, urn: &str) -> Option<PathBuf> {
        if let Some(path) = self.resolve_clean_path(urn) {
            return Some(path);
        }
        let transcoder = self.ready_transcoder()?;
        if lock(&self.transcoding).insert(urn.to_string()) {
            self.run_transcode(transcoder.as_ref(), urn).await.ok();
            lock(&self.transcoding).remove(urn);
        } else {
            for _ in 0..CLEAN_WAIT_STEPS {
                if self.resolve_clean_path(urn).is_some() {
                    break;
                }
                tokio::time::sleep(CLEAN_WAIT_STEP).await;
            }
        }
        self.resolve_clean_path(urn)
    }

    async fn fetch_cover(&self, url: &str) -> Option<Vec<u8>> {
        let image = self.net.fetch_image(url).await;
        let usable = (200..300).contains(&image.status)
            && !image.data.is_empty()
            && image.data.len() <= MAX_COVER_BYTES;
        usable.then_some(image.data)
    }

    pub async fn save_cover(&self, urls: &[String], dest: &Path) -> Result<(), String> {
        for url in urls {
            if let Some(bytes) = self.fetch_cover(url).await {
                return tokio::fs::write(dest, bytes)
                    .await
                    .map_err(|error| format!("Write failed: {error}"));
            }
        }
        Err("Cover is unavailable".into())
    }

    pub async fn export_track(
        &self,
        req: Request,
        dest: &Path,
        cover_url: Option<String>,
        format: ExportFormat,
        tags: &ExportTags,
    ) -> Result<(), String> {
        self.export_track_with_effects(req, dest, cover_url, format, tags, None)
            .await
    }

    pub async fn export_track_with_effects(
        &self,
        req: Request,
        dest: &Path,
        cover_url: Option<String>,
        format: ExportFormat,
        tags: &ExportTags,
        effects: Option<ExportEffects>,
    ) -> Result<(), String> {
        let effects = effects.and_then(ExportEffects::normalized);
        let urn = req.urn.clone();
        let _hold = self.hold_for_export(&urn);
        let entry = self.ensure_cached(req).await?;
        let mut source_path = PathBuf::from(&entry.path);

        if let Some(transcoder) = self.ready_transcoder() {
            if let Some(clean) = self.ensure_clean_for_export(&urn).await {
                source_path = clean;
            }
            if self.is_clean_path(&source_path) {
                let cover = match cover_url.filter(|url| !url.is_empty()) {
                    Some(url) => self.fetch_cover(&url).await,
                    None => None,
                };
                let job = |cover: Option<Vec<u8>>| ExportJob {
                    audio: source_path.clone(),
                    cover,
                    dest: dest.to_path_buf(),
                    format,
                    tags: tags.clone(),
                    effects,
                };
                return match transcoder.export(job(cover.clone())).await {
                    Err(error) if cover.is_some() => {
                        tracing::warn!(
                            "[TrackCache] export with cover failed ({error}), retrying without"
                        );
                        transcoder.export(job(None)).await
                    }
                    other => other,
                };
            }
        }

        if effects.is_some() {
            return Err(
                "Cannot export with speed/pitch effects: audio transcoder is unavailable".into(),
            );
        }
        if format == ExportFormat::Mp3 {
            return Err("Cannot export to mp3: audio transcoder is unavailable".into());
        }
        let fallback = self.resolve_path(&urn).unwrap_or(source_path);
        if self.is_clean_path(&fallback) || is_m4a(&fallback).await {
            tokio::fs::copy(&fallback, dest)
                .await
                .map_err(|error| format!("Copy failed: {error}"))?;
            return Ok(());
        }
        Err("Cannot export to m4a: audio transcoder is still preparing or unavailable".into())
    }

    pub async fn export_to_dir(
        &self,
        req: Request,
        dir: &Path,
        file_name: &str,
        cover_url: Option<String>,
        format: ExportFormat,
        tags: &ExportTags,
    ) -> Result<ExportOutcome, String> {
        self.export_to_dir_with_options(
            req,
            dir,
            file_name,
            ExportOptions {
                cover_url,
                format,
                tags: tags.clone(),
                effects: None,
            },
        )
        .await
    }

    pub async fn export_to_dir_with_options(
        &self,
        req: Request,
        dir: &Path,
        file_name: &str,
        options: ExportOptions,
    ) -> Result<ExportOutcome, String> {
        let name =
            plain_file_name(file_name).ok_or_else(|| format!("bad file name: {file_name}"))?;
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|error| format!("Cannot create folder: {error}"))?;
        let dest = dir.join(name);
        let path = dest.to_string_lossy().into_owned();
        let existing = tokio::fs::metadata(&dest)
            .await
            .map(|meta| meta.len())
            .unwrap_or(0);
        if existing > 0 {
            return Ok(ExportOutcome {
                path,
                skipped: true,
            });
        }
        self.export_track_with_effects(
            req,
            &dest,
            options.cover_url,
            options.format,
            &options.tags,
            options.effects,
        )
        .await?;
        Ok(ExportOutcome {
            path,
            skipped: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::plain_file_name;

    #[test]
    fn only_plain_file_names_pass() {
        assert_eq!(
            plain_file_name(" Artist - Song.m4a "),
            Some("Artist - Song.m4a")
        );
        for name in ["", "..", "a/b.m4a", "a\\b.m4a", "C:x.m4a", "x\n.m4a"] {
            assert_eq!(plain_file_name(name), None, "{name:?}");
        }
    }
}
