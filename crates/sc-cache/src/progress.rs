use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use sc_app::Family;

use crate::meta::DownloadSource;
use crate::types::DownloadProgress;

#[derive(Clone)]
pub(crate) struct Reporter {
    family: Family<DownloadProgress>,
    urn: Arc<str>,
}

impl Reporter {
    pub(crate) fn new(family: Family<DownloadProgress>, urn: &str) -> Self {
        Self {
            family,
            urn: urn.into(),
        }
    }

    pub(crate) fn urn(&self) -> &str {
        &self.urn
    }

    pub(crate) fn begin(&self) {
        self.family.set(
            &self.urn,
            DownloadProgress {
                downloaded: 0,
                total: 0,
                progress: 0.0,
                source: None,
            },
        );
    }

    pub(crate) fn bytes(&self, source: DownloadSource, downloaded: u64, total: u64) {
        let progress = if total == 0 {
            0.0
        } else {
            (downloaded as f64 / total as f64).min(1.0)
        };
        let next = DownloadProgress {
            downloaded,
            total,
            progress,
            source: Some(source),
        };
        if self
            .family
            .read(&self.urn, |cur| *cur == next)
            .unwrap_or(false)
        {
            return;
        }
        self.family.set(&self.urn, next);
    }

    pub(crate) fn fraction(&self, source: DownloadSource) -> impl Fn(f64) + Send + Sync + 'static {
        let reporter = self.clone();
        let emitted = AtomicU32::new(0);
        move |progress| {
            let progress = progress.clamp(0.0, 1.0);
            let percent = (progress * 100.0) as u32;
            if emitted.fetch_max(percent, Ordering::Relaxed) < percent {
                reporter.family.set(
                    &reporter.urn,
                    DownloadProgress {
                        downloaded: 0,
                        total: 0,
                        progress,
                        source: Some(source),
                    },
                );
            }
        }
    }

    pub(crate) fn end(&self) {
        self.family.remove(&self.urn);
    }
}

pub(crate) struct Tracking(pub(crate) Reporter);

impl Tracking {
    pub(crate) fn begin(reporter: Reporter) -> Self {
        reporter.begin();
        Self(reporter)
    }
}

impl Drop for Tracking {
    fn drop(&mut self) {
        self.0.end();
    }
}
