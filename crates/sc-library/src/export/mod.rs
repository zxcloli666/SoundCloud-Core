pub(crate) mod names;
mod pick;
mod plan;
mod save;
mod types;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use sc_cache::{
    Ask, ExportEffects, ExportFormat, ExportOptions, PlaybackQuality, Priority, Request,
};
use sc_model::Track;
use sc_rpc::RpcError;

use crate::export::names::sanitize_filename;
use crate::export::plan::{ExportSource, Plan};
use crate::keys::ListKey;
use crate::library::Library;
use crate::notice::LibraryNotice;

pub use save::SaveNames;
pub use types::{CollectionExport, ExportStatus};
pub(crate) use types::{cover_source, label_of, playable};

pub const EXPORT_KEY: &str = "library.export";

const PARALLEL_EXPORTS: usize = 2;

impl Library {
    pub fn export_collection(
        &self,
        key: ListKey,
        title: &str,
        format: ExportFormat,
        root: &Path,
    ) -> bool {
        self.export_collection_with_effects(key, title, format, root, None)
    }

    pub fn export_collection_with_effects(
        &self,
        key: ListKey,
        title: &str,
        format: ExportFormat,
        root: &Path,
        effects: Option<ExportEffects>,
    ) -> bool {
        let scope = key.id();
        self.start_export(
            scope,
            title,
            format,
            root,
            ExportSource::Collection(key),
            effects,
        )
    }

    pub fn export_tracks(
        &self,
        scope: &str,
        title: &str,
        urns: Vec<String>,
        format: ExportFormat,
        root: &Path,
        effects: Option<ExportEffects>,
    ) -> bool {
        self.start_export(
            scope.to_string(),
            title,
            format,
            root,
            ExportSource::Tracks(urns),
            effects,
        )
    }

    pub fn export_cached(
        &self,
        title: &str,
        format: ExportFormat,
        root: &Path,
        effects: Option<ExportEffects>,
    ) -> bool {
        self.start_export(
            "cached".to_string(),
            title,
            format,
            root,
            ExportSource::Cached,
            effects,
        )
    }

    fn start_export(
        &self,
        scope: String,
        title: &str,
        format: ExportFormat,
        root: &Path,
        source: ExportSource,
        effects: Option<ExportEffects>,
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
            scope: scope.clone(),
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
        self.0.runtime.spawn(async move {
            library
                .run_export(scope, source, dir, format, effects)
                .await
        });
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

    async fn run_export(
        self,
        scope: String,
        source: ExportSource,
        dir: PathBuf,
        format: ExportFormat,
        effects: Option<ExportEffects>,
    ) {
        let plan = match self.build_export_plan(source, dir, format, effects).await {
            Ok(plan) => plan,
            Err(error) => {
                tracing::warn!(scope = %scope, "[Library] export aborted: {error}");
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
                .export_to_dir_with_options(
                    self.cache_request(track),
                    &plan.dir,
                    &plan.names[index],
                    ExportOptions {
                        cover_url: cover_source(track),
                        format: plan.format,
                        tags: plan.tags[index].clone(),
                        effects: plan.effects,
                    },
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
