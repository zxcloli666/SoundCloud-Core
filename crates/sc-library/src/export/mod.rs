pub(crate) mod names;
mod pick;
mod save;
mod types;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use sc_api::ApiError;
use sc_cache::{Ask, ExportFormat, ExportTags, PlaybackQuality, Priority, Request, renumber};
use sc_model::Track;
use sc_rpc::RpcError;

use crate::export::names::{numbered_file_names, sanitize_filename};
use crate::items::Item;
use crate::keys::ListKey;
use crate::library::Library;
use crate::notice::LibraryNotice;

pub use save::SaveNames;
pub use types::{CollectionExport, ExportStatus};
pub(crate) use types::{cover_source, label_of, playable};

pub const EXPORT_KEY: &str = "library.export";

const PARALLEL_EXPORTS: usize = 2;

struct Plan {
    tracks: Vec<Track>,
    tags: Vec<ExportTags>,
    names: Vec<String>,
    dir: PathBuf,
    format: ExportFormat,
}

impl Library {
    pub fn export_collection(
        &self,
        key: ListKey,
        title: &str,
        format: ExportFormat,
        root: &Path,
    ) -> bool {
        if self.export_running() {
            return false;
        }
        self.0.export_cancel.store(false, Ordering::SeqCst);
        *self
            .0
            .export_first_path
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        self.0.export.set(Some(CollectionExport {
            scope: key.id(),
            title: title.to_string(),
            format,
            status: ExportStatus::Preparing,
            cancelling: false,
            total: 0,
            done: 0,
            failed: 0,
            skipped: 0,
            has_file: false,
        }));
        let library = self.clone();
        let dir = root.join(sanitize_filename(title));
        self.0
            .runtime
            .spawn(async move { library.run_export(key, dir, format).await });
        true
    }

    pub fn cancel_export(&self) {
        if !self.export_running() {
            return;
        }
        self.0.export_cancel.store(true, Ordering::SeqCst);
        self.patch_export(|job| job.cancelling = true);
    }

    pub fn reveal_export(&self) -> Result<bool, RpcError> {
        let path = self
            .0
            .export_first_path
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|(_, path)| path.clone());
        let Some(path) = path else {
            return Ok(false);
        };
        self.0.opener.reveal_path(&path)?;
        Ok(true)
    }

    pub(crate) fn export_running(&self) -> bool {
        self.0.export.read(|job| {
            job.as_ref().is_some_and(|job| {
                matches!(job.status, ExportStatus::Preparing | ExportStatus::Running)
            })
        })
    }

    async fn run_export(self, key: ListKey, dir: PathBuf, format: ExportFormat) {
        let plan = match self.export_plan(&key, dir, format).await {
            Ok(plan) => plan,
            Err(error) => {
                tracing::warn!(list = %key.id(), "[Library] export aborted: {error}");
                let status = if self.0.export_cancel.load(Ordering::SeqCst) {
                    ExportStatus::Cancelled
                } else {
                    ExportStatus::Failed
                };
                self.finish_export(status);
                return;
            }
        };
        let total = plan.tracks.len();
        self.patch_export(|job| {
            job.status = ExportStatus::Running;
            job.total = total;
        });
        let next = AtomicUsize::new(0);
        let workers = (0..PARALLEL_EXPORTS).map(|_| self.export_worker(&plan, &next));
        futures_util::future::join_all(workers).await;
        let cancelled = self.0.export_cancel.load(Ordering::SeqCst);
        self.finish_export(if cancelled {
            ExportStatus::Cancelled
        } else {
            ExportStatus::Done
        });
    }

    fn finish_export(&self, status: ExportStatus) {
        self.patch_export(|job| job.status = status);
        let final_job = self.0.export.get();
        if let Some(job) = final_job {
            self.0.notice.emit(&LibraryNotice::ExportFinished {
                scope: job.scope,
                title: job.title,
                format: job.format,
                status,
                total: job.total,
                done: job.done,
                failed: job.failed,
                skipped: job.skipped,
                has_file: job.has_file,
            });
        }
    }

    async fn export_worker(&self, plan: &Plan, next: &AtomicUsize) {
        while !self.0.export_cancel.load(Ordering::SeqCst) {
            let index = next.fetch_add(1, Ordering::SeqCst);
            let Some(track) = plan.tracks.get(index) else {
                return;
            };
            let outcome = self
                .0
                .cache
                .export_to_dir(
                    self.cache_request(track),
                    &plan.dir,
                    &plan.names[index],
                    cover_source(track),
                    plan.format,
                    &plan.tags[index],
                )
                .await;
            if let Ok(outcome) = &outcome {
                let mut first = self
                    .0
                    .export_first_path
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                if first.as_ref().is_none_or(|(earliest, _)| index < *earliest) {
                    *first = Some((index, PathBuf::from(&outcome.path)));
                }
            }
            self.patch_export(|job| {
                job.done += 1;
                match &outcome {
                    Ok(outcome) => {
                        if outcome.skipped {
                            job.skipped += 1;
                        }
                        job.has_file = true;
                    }
                    Err(_) => job.failed += 1,
                }
            });
            if let Err(error) = outcome {
                tracing::warn!(urn = %track.urn, "[Library] export failed: {error}");
            }
        }
    }

    async fn export_plan(
        &self,
        key: &ListKey,
        dir: PathBuf,
        format: ExportFormat,
    ) -> Result<Plan, String> {
        let mut seen = HashSet::new();
        let tracks: Vec<Track> = self
            .collect_tracks(key)
            .await
            .map_err(|error| error.to_string())?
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
        })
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

    pub(crate) fn cache_request(&self, track: &Track) -> Request {
        let storage_quality = track
            .scd_meta
            .as_ref()
            .and_then(|meta| meta.storage_quality)
            .and_then(|quality| serde_json::to_value(quality).ok())
            .and_then(|value| value.as_str().and_then(PlaybackQuality::parse));
        let ask = Ask {
            duration_ms: Some(u64::from(track.full_duration.unwrap_or(track.duration))),
            storage_quality,
            quality: None,
        };
        self.0
            .cache
            .request_for(&track.urn, &ask, Priority::Playback, false)
    }

    fn patch_export(&self, change: impl FnOnce(&mut CollectionExport)) {
        self.0.export.update(|job| {
            if let Some(job) = job.as_mut() {
                change(job);
            }
        });
    }
}
